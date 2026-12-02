/*
 * Approximate Indian cash-equity charges. Educational simulator, not a broker
 * contract note. Rates are configurable constants with an effective date so a
 * later change is a visible decision rather than a silent edit.
 *
 * Intraday (MIS): brokerage min(0.03%, ₹20), STT 0.025% on sell, stamp 0.003%
 * on buy, exchange txn + SEBI both sides, 18% GST on brokerage+txn+SEBI.
 * Delivery (CNC): brokerage ₹0, STT 0.1% both sides, stamp 0.015% on buy,
 * DP ₹13.50+GST on sell, 18% GST on txn+SEBI+DP.
 */

export const CHARGES_VERSION = '2026-12-01';

const RATES = {
  NSE: {
    txn: 0.0000297, // 0.00297%
    stampIntraday: 0.00003,
    stampDelivery: 0.00015,
    dpPerScrip: 13.5,
  },
  BSE: {
    txn: 0.0000375, // 0.00375%
    stampIntraday: 0.00003,
    stampDelivery: 0.00015,
    dpPerScrip: 13.5,
  },
};

const COMMON = {
  brokeragePct: 0.0003,
  brokerageMax: 20,
  sttIntradaySell: 0.00025,
  sttDelivery: 0.001,
  sebi: 0.000001, // ₹10 per crore
  gst: 0.18,
};

/**
 * @param {{side:'BUY'|'SELL', product:'MIS'|'CNC', notional:number, exchange?:string}} input
 * @returns {{total:number, breakdown:Record<string, number>, version:string}}
 */
export function computeCharges({side, product, notional, exchange = 'NSE'}) {
  const r = RATES[exchange] ?? RATES.NSE;
  const n = Math.max(0, +notional || 0);
  const intraday = product === 'MIS';
  const buy = side === 'BUY';
  const b = {};

  b.brokerage = intraday ? Math.min(n * COMMON.brokeragePct, COMMON.brokerageMax) : 0;
  b.stt = intraday
    ? (buy ? 0 : n * COMMON.sttIntradaySell)
    : n * COMMON.sttDelivery;
  b.txn = n * r.txn;
  b.sebi = n * COMMON.sebi;
  b.stamp = buy ? n * (intraday ? r.stampIntraday : r.stampDelivery) : 0;
  b.dp = !intraday && !buy ? r.dpPerScrip : 0;
  b.gst = (b.brokerage + b.txn + b.sebi + b.dp) * COMMON.gst;

  for (const k of Object.keys(b)) b[k] = Math.round(b[k] * 100) / 100;
  const total = Math.round(Object.values(b).reduce((a, v) => a + v, 0) * 100) / 100;
  return {total, breakdown: b, version: CHARGES_VERSION};
}

export function chargeRates(exchange = 'NSE') {
  return {...COMMON, ...(RATES[exchange] ?? RATES.NSE)};
}
