/** The events Kable celebrates. When two overlap, the first one decides the theme. */
export const EVENTS = ["crstms", "nwyr", "hlwn", "est", "brtd", "apfl"] as const;

export type EventId = (typeof EVENTS)[number];

/** First and last day of each event as `month * 100 + day`, both included. */
const PERIODS: Record<EventId, [first: number, last: number]> = {
  crstms: [1220, 1228],
  nwyr: [1231, 110],
  hlwn: [1025, 1031],
  est: [320, 410],
  brtd: [713, 714],
  apfl: [401, 410],
};

export function isEventId(value: unknown): value is EventId {
  return EVENTS.includes(value as EventId);
}

export function isEventOn(event: EventId, date: Date): boolean {
  const [first, last] = PERIODS[event];
  const day = (date.getMonth() + 1) * 100 + date.getDate();

  // New year starts in one year and ends in the next.
  return first <= last ? day >= first && day <= last : day >= first || day <= last;
}
