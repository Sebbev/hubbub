//! Sign-in with Twitch in the user's own browser (authorization code + PKCE).
//! The app never sees a password and has no client secret.

use crate::Endpoints;
use anyhow::{Context, Result, anyhow, bail};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

/// "Hubbub Chat" at dev.twitch.tv/console, a public client: this names the app to
/// Twitch and is visible in every sign-in address, so it isn't a secret.
pub const CLIENT_ID: &str = "8ag8vsnrfq568azok6nnvx8yue7kzr";
/// Must match the redirect address registered there.
pub const REDIRECT_PORT: u16 = 3000;

const FOLLOWS: &str = "user:read:follows";
pub const FOLLOWERS: &str = "moderator:read:followers";
pub const CLIPS: &str = "clips:edit";
/// Both sending and receiving.
pub const WHISPERS: &str = "user:manage:whispers";
/// Slow mode, emote-only and the like.
pub const CHAT_MODES: &str = "moderator:manage:chat_settings";
pub const CHAT_SCOPES: &[&str] = &["user:write:chat", "user:read:emotes", FOLLOWS, CLIPS, WHISPERS];
/// Only asked for when the user turns on mod tools.
pub const MOD_SCOPES: &[&str] = &[
    "user:read:moderated_channels",
    "moderator:manage:banned_users",
    "moderator:manage:chat_messages",
    "moderator:manage:automod",
    "moderator:manage:unban_requests",
    CHAT_MODES,
];
/// Only asked for when the user turns on the tools for their own stream.
pub const STREAM_SCOPES: &[&str] = &[
    "channel:manage:broadcast",
    FOLLOWERS,
    "channel:read:subscriptions",
    "channel:read:redemptions",
    "bits:read",
    CHAT_MODES,
];

/// Ads, raids and shoutouts, which came later. Part of the same tools.
pub const SHOW_SCOPES: &[&str] = &[
    "channel:edit:commercial",
    "channel:read:ads",
    "channel:manage:ads",
    "channel:manage:raids",
    "moderator:manage:shoutouts",
];

/// Polls and predictions, which came after those.
pub const VOTE_SCOPES: &[&str] = &["channel:manage:polls", "channel:manage:predictions"];

/// What a sign-in asks for besides reading and writing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tools {
    pub moderator: bool,
    pub streamer: bool,
}

impl Tools {
    pub fn scopes(self) -> Vec<&'static str> {
        let mut scopes = CHAT_SCOPES.to_vec();
        for (on, more) in [
            (self.moderator, MOD_SCOPES),
            (self.streamer, STREAM_SCOPES),
            (self.streamer, SHOW_SCOPES),
            (self.streamer, VOTE_SCOPES),
        ] {
            for scope in more.iter().filter(|_| on) {
                if !scopes.contains(scope) {
                    scopes.push(scope);
                }
            }
        }
        scopes
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    pub access: String,
    pub refresh: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub login: String,
    pub scopes: Vec<String>,
}

impl Account {
    pub fn can_moderate(&self) -> bool {
        // Those who turned mod tools on before chat modes came along keep the rest.
        MOD_SCOPES.iter().filter(|s| **s != CHAT_MODES).all(|s| self.can(s))
    }

    pub fn can_stream(&self) -> bool {
        STREAM_SCOPES.iter().all(|s| self.can(s))
    }

    /// Whether ads, raids and shoutouts work too.
    pub fn can_run_show(&self) -> bool {
        SHOW_SCOPES.iter().all(|s| self.can(s))
    }

    pub fn can_hold_votes(&self) -> bool {
        VOTE_SCOPES.iter().all(|s| self.can(s))
    }

    /// What signing in again must not take away.
    pub fn tools(&self) -> Tools {
        Tools { moderator: self.can_moderate(), streamer: self.can_stream() }
    }

    pub fn can(&self, scope: &str) -> bool {
        self.scopes.iter().any(|have| have == scope)
    }

    /// False when signing in again would allow something new.
    pub fn up_to_date(&self) -> bool {
        CHAT_SCOPES.iter().all(|s| self.can(s))
            && (!self.can_moderate() || self.can(CHAT_MODES))
            && (!self.can_stream() || (self.can_run_show() && self.can_hold_votes()))
    }

    /// False for those who signed in before Hubbub asked for this.
    pub fn can_see_followed(&self) -> bool {
        self.can(FOLLOWS)
    }
}

pub trait TokenStore: Send + Sync {
    fn load(&self) -> Option<Tokens>;
    fn save(&self, tokens: Option<&Tokens>) -> Result<()>;
}

/// The system's own password store: Keychain, Credential Manager or Secret Service.
pub struct Keychain;

impl Keychain {
    fn entry() -> Result<keyring::Entry> {
        Ok(keyring::Entry::new(crate::APP_ID, "twitch-tokens")?)
    }
}

impl TokenStore for Keychain {
    fn load(&self) -> Option<Tokens> {
        serde_json::from_str(&Self::entry().ok()?.get_password().ok()?).ok()
    }

    fn save(&self, tokens: Option<&Tokens>) -> Result<()> {
        let entry = Self::entry()?;
        match tokens {
            Some(tokens) => entry.set_password(&serde_json::to_string(tokens)?)?,
            None => match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => {}
                Err(error) => return Err(error.into()),
            },
        }
        Ok(())
    }
}

/// Forgets everything on exit. Used by tests and when `CHAT_HOME` is set.
#[derive(Default)]
pub struct InMemory(std::sync::Mutex<Option<Tokens>>);

impl InMemory {
    pub fn with(tokens: Tokens) -> Self {
        Self(Some(tokens).into())
    }
}

impl TokenStore for InMemory {
    fn load(&self) -> Option<Tokens> {
        self.0.lock().unwrap().clone()
    }

    fn save(&self, tokens: Option<&Tokens>) -> Result<()> {
        *self.0.lock().unwrap() = tokens.cloned();
        Ok(())
    }
}

fn random_url_safe() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

pub struct SignIn {
    pub url: String,
    listeners: Vec<TcpListener>,
    verifier: String,
    state: String,
    redirect: String,
}

impl SignIn {
    pub async fn start(
        ends: &Endpoints,
        client_id: &str,
        scopes: &[&str],
        port: u16,
    ) -> Result<Self> {
        // Browsers may resolve "localhost" to either address.
        let mut listeners = Vec::new();
        for host in ["127.0.0.1", "::1"] {
            listeners.extend(TcpListener::bind((host, port)).await.ok());
        }
        let port = listeners
            .first()
            .ok_or_else(|| {
                anyhow!("Port {port} is in use by another program, so sign-in can't finish")
            })?
            .local_addr()?
            .port();
        let (verifier, state) = (random_url_safe(), random_url_safe());
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let redirect = format!("http://localhost:{port}");
        let url = reqwest::Url::parse_with_params(
            &format!("{}/authorize", ends.id),
            [
                ("response_type", "code"),
                ("client_id", client_id),
                ("redirect_uri", &redirect),
                ("scope", &scopes.join(" ")),
                ("state", &state),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
            ],
        )?;
        Ok(Self { url: url.into(), listeners, verifier, state, redirect })
    }

    /// Waits for the browser to come back, then trades the code for tokens.
    pub async fn finish(
        self,
        http: &reqwest::Client,
        ends: &Endpoints,
        client_id: &str,
    ) -> Result<Tokens> {
        let code = timeout(Duration::from_secs(300), self.wait_for_code())
            .await
            .map_err(|_| anyhow!("Sign-in timed out"))??;
        request_tokens(
            http,
            ends,
            &[
                ("client_id", client_id),
                ("code", &code),
                ("code_verifier", &self.verifier),
                ("grant_type", "authorization_code"),
                ("redirect_uri", &self.redirect),
            ],
        )
        .await
    }

    async fn wait_for_code(&self) -> Result<String> {
        loop {
            let (mut stream, _) = match self.listeners.as_slice() {
                [only] => only.accept().await?,
                [a, b, ..] => tokio::select! { s = a.accept() => s?, s = b.accept() => s? },
                [] => bail!("nothing to listen on"),
            };
            let Ok(Ok(path)) = timeout(Duration::from_secs(5), read_path(&mut stream)).await else {
                continue;
            };
            let Ok(url) = reqwest::Url::parse(&format!("http://localhost{path}")) else { continue };
            let get =
                |key: &str| url.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.into_owned());
            // Ignore anything that isn't the answer to our own request.
            if get("state").as_deref() != Some(self.state.as_str()) {
                respond(&mut stream, "404 Not Found", "Nothing here.").await;
                continue;
            }
            if let Some(code) = get("code") {
                respond(
                    &mut stream,
                    "200 OK",
                    "Signed in. You can close this tab and go back to the app.",
                )
                .await;
                return Ok(code);
            }
            respond(&mut stream, "200 OK", "Sign-in was cancelled. You can close this tab.").await;
            bail!("Sign-in was cancelled");
        }
    }
}

async fn read_path(stream: &mut TcpStream) -> Result<String> {
    let mut request = Vec::new();
    let mut chunk = [0; 2048];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") && request.len() < 16_384 {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        request.extend_from_slice(&chunk[..n]);
    }
    let text = String::from_utf8_lossy(&request);
    let path = text.split_whitespace().nth(1).context("bad request")?;
    Ok(path.to_owned())
}

async fn respond(stream: &mut TcpStream, status: &str, text: &str) {
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>Sign-in</title>\
         <body style=\"background:#16181c;color:#e6e8eb;font:16px system-ui;margin:20vh auto;max-width:28em;text-align:center\">{text}"
    );
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await.ok();
    stream.shutdown().await.ok();
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: String,
}

async fn request_tokens(
    http: &reqwest::Client,
    ends: &Endpoints,
    form: &[(&str, &str)],
) -> Result<Tokens> {
    let response = http.post(format!("{}/token", ends.id)).form(form).send().await?;
    if !response.status().is_success() {
        bail!("Twitch refused the sign-in ({})", response.status());
    }
    let tokens: TokenResponse = response.json().await?;
    Ok(Tokens { access: tokens.access_token, refresh: tokens.refresh_token })
}

/// Holds the current tokens and renews them when Twitch says they expired.
pub struct Session {
    pub account: Account,
    pub client_id: String,
    tokens: tokio::sync::Mutex<Tokens>,
    store: Arc<dyn TokenStore>,
    http: reqwest::Client,
    ends: Endpoints,
}

impl Session {
    pub async fn open(
        http: reqwest::Client,
        ends: Endpoints,
        client_id: String,
        tokens: Tokens,
        store: Arc<dyn TokenStore>,
    ) -> Result<Self> {
        let (tokens, account) = match validate(&http, &ends, &tokens.access).await? {
            Some(account) => (tokens, account),
            None => {
                let tokens = refresh(&http, &ends, &client_id, &tokens.refresh).await?;
                // Refresh tokens work once, so save the new one before anything else.
                store.save(Some(&tokens))?;
                let account = validate(&http, &ends, &tokens.access)
                    .await?
                    .context("Twitch did not accept the renewed sign-in")?;
                (tokens, account)
            }
        };
        store.save(Some(&tokens))?;
        Ok(Self { account, client_id, tokens: tokens.into(), store, http, ends })
    }

    pub async fn access_token(&self) -> String {
        self.tokens.lock().await.access.clone()
    }

    /// Renews the token unless another task already replaced `expired`.
    pub async fn renew(&self, expired: &str) -> Result<String> {
        let mut tokens = self.tokens.lock().await;
        if tokens.access == expired {
            let fresh = refresh(&self.http, &self.ends, &self.client_id, &tokens.refresh).await?;
            self.store.save(Some(&fresh))?;
            *tokens = fresh;
        }
        Ok(tokens.access.clone())
    }

    /// Tells Twitch that the sign-in is over, so that nobody can use its token any more.
    pub async fn revoke(&self) -> Result<()> {
        let token = self.access_token().await;
        let form = [("client_id", self.client_id.as_str()), ("token", token.as_str())];
        let request = self.http.post(format!("{}/revoke", self.ends.id)).form(&form);
        request.send().await?.error_for_status()?;
        Ok(())
    }

    /// Twitch requires apps to check their token every hour.
    pub async fn check(&self) -> Result<()> {
        let token = self.access_token().await;
        if validate(&self.http, &self.ends, &token).await?.is_none() {
            self.renew(&token).await?;
        }
        Ok(())
    }
}

async fn refresh(
    http: &reqwest::Client,
    ends: &Endpoints,
    client_id: &str,
    token: &str,
) -> Result<Tokens> {
    let form =
        [("client_id", client_id), ("grant_type", "refresh_token"), ("refresh_token", token)];
    request_tokens(http, ends, &form)
        .await
        .context("Your sign-in has expired. Please sign in again")
}

/// `None` means the token is no longer valid.
async fn validate(
    http: &reqwest::Client,
    ends: &Endpoints,
    token: &str,
) -> Result<Option<Account>> {
    #[derive(Deserialize)]
    struct Valid {
        login: String,
        user_id: String,
        #[serde(default)]
        scopes: Option<Vec<String>>,
    }
    let request =
        http.get(format!("{}/validate", ends.id)).header("Authorization", format!("OAuth {token}"));
    let response = request.send().await?;
    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Ok(None);
    }
    let valid: Valid = response.error_for_status()?.json().await?;
    Ok(Some(Account {
        id: valid.user_id,
        login: valid.login,
        scopes: valid.scopes.unwrap_or_default(),
    }))
}
