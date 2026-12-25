//! Reads real public chats anonymously: `cargo run --example live -- xqc 15`

use chat_core::{
    Command, Endpoints, Engine, Event, Settings, Token, auth::InMemory, settings::Paths,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::{Duration, Instant},
};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let secs = args.last().and_then(|a| a.parse().ok()).unwrap_or(15);
    let channels: BTreeSet<String> =
        args.iter().filter(|a| a.parse::<u64>().is_err()).cloned().collect();
    let home = std::env::temp_dir().join("chat-live");
    let (engine, mut rx) = Engine::start(
        Paths::under(&home),
        Settings::default(),
        Endpoints::default(),
        Arc::new(InMemory::default()),
    )?;
    engine.send(Command::SetChannels(channels));
    let (started, mut messages, mut used) = (Instant::now(), 0, BTreeMap::<_, usize>::new());
    let (mut images, mut asked) = ((0, 0, 0), BTreeSet::new());
    while started.elapsed() < Duration::from_secs(secs) {
        let Ok(event) = rx.try_recv() else {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        };
        match event {
            Event::Connection { connected } => {
                println!("{:.1?} connected: {connected}", started.elapsed())
            }
            Event::ChannelReady { channel, id } => {
                println!("{:.1?} #{channel} is {id}", started.elapsed())
            }
            Event::Emotes { channel, index } => {
                println!("{:.1?} #{channel}: {} emotes", started.elapsed(), index.len())
            }
            Event::ChannelProblem { channel, text } => println!("#{channel}: {text}"),
            Event::Messages { messages: list, .. } => {
                messages += list.len();
                for token in list.iter().flat_map(|m| &m.tokens) {
                    if let Token::Emote(emote) = token {
                        *used.entry(emote.provider).or_default() += 1;
                        if asked.insert(emote.url_2x.clone()) {
                            engine.send(Command::LoadImage {
                                key: emote.url_2x.clone(),
                                url: emote.url_2x.clone(),
                                height: 56,
                            });
                        }
                    }
                }
            }
            Event::Image { key: url, result, .. } => match result {
                Ok(image) => {
                    images = (images.0 + 1, images.1 + image.frames.len(), images.2 + image.bytes())
                }
                Err(error) => println!("{url}: {error:#}"),
            },
            _ => {}
        }
    }
    println!("{messages} messages in {secs} s, emotes used {used:?}");
    println!("{} images, {} frames, {:.1} MB decoded", images.0, images.1, images.2 as f64 / 1e6);
    Ok(())
}
