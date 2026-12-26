type Umami = { track(event: string, data?: Record<string, string | number>): void };

/** Counts something a visitor did. Never pass on anything they wrote. */
export function track(event: string, data?: Record<string, string | number>) {
	// Missing in development, on copies of the site and when a blocker stops it.
	(window as { umami?: Umami }).umami?.track(event, data);
}
