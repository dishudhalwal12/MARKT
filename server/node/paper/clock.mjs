/* IST market clock. All paper-trading decisions use Asia/Kolkata, never local time. */

const PARTS = new Intl.DateTimeFormat('en-GB', {
  timeZone: 'Asia/Kolkata',
  year: 'numeric', month: '2-digit', day: '2-digit',
  hour: '2-digit', minute: '2-digit', second: '2-digit',
  weekday: 'short', hourCycle: 'h23',
});

export function istParts(ts = Date.now()) {
  const out = {};
  for (const p of PARTS.formatToParts(new Date(ts))) {
    if (p.type !== 'literal') out[p.type] = p.value;
  }
  return {
    year: +out.year, month: +out.month, day: +out.day,
    hour: +out.hour, minute: +out.minute, second: +out.second,
    weekday: out.weekday,
  };
}

export function dayKey(ts = Date.now()) {
  const p = istParts(ts);
  return `${p.year}-${String(p.month).padStart(2, '0')}-${String(p.day).padStart(2, '0')}`;
}

export function minutesOfDay(ts = Date.now()) {
  const p = istParts(ts);
  return p.hour * 60 + p.minute;
}

export function timeLabel(ts = Date.now()) {
  const p = istParts(ts);
  return `${String(p.hour).padStart(2, '0')}:${String(p.minute).padStart(2, '0')}`;
}

/** NSE/BSE cash session. Holidays are not asserted here: stale upstream quotes do that job. */
export function sessionState(ts = Date.now()) {
  const p = istParts(ts);
  const m = p.hour * 60 + p.minute;
  const weekend = p.weekday === 'Sat' || p.weekday === 'Sun';
  if (weekend) return {open: false, phase: 'weekend', label: 'Weekend'};
  if (m < 540) return {open: false, phase: 'pre_market', label: 'Pre-market'};
  if (m < 555) return {open: false, phase: 'pre_open', label: 'Pre-open'};
  if (m < 915) return {open: true, phase: 'open', label: 'Market open'};
  if (m < 930) return {open: true, phase: 'closing', label: 'Closing'};
  return {open: false, phase: 'closed', label: 'Closed'};
}

export function squareOffDue(ts = Date.now()) {
  const p = istParts(ts);
  if (p.weekday === 'Sat' || p.weekday === 'Sun') return false;
  const m = p.hour * 60 + p.minute;
  return m >= 915 && m < 930; // 15:15–15:30 IST
}

export function dayExpired(ts = Date.now()) {
  const p = istParts(ts);
  if (p.weekday === 'Sat' || p.weekday === 'Sun') return true;
  return p.hour * 60 + p.minute >= 930; // after 15:30 IST
}

export function roundTick(price, tick = 0.05) {
  if (!Number.isFinite(+price)) return null;
  return Math.round((Math.round((+price) / tick) * tick) * 100) / 100;
}

export function round2(v) {
  return Math.round((+v + Number.EPSILON) * 100) / 100;
}

export function clamp(v, lo, hi) {
  return Math.min(hi, Math.max(lo, v));
}
