function digitClass(digits: number[]): string {
  const uniq = [...new Set(digits)].sort((a, b) => a - b);
  if (uniq.length === 0) return "";
  if (uniq.length === 1) return String(uniq[0]);
  if (uniq.length === 10) return "\\d";
  let out = "";
  let i = 0;
  while (i < uniq.length) {
    let j = i;
    while (j + 1 < uniq.length && uniq[j + 1] === uniq[j] + 1) j++;
    const span = j - i + 1;
    if (span >= 3) {
      out += `${uniq[i]}-${uniq[j]}`;
    } else {
      for (let k = i; k <= j; k++) out += String(uniq[k]);
    }
    i = j + 1;
  }
  return `[${out}]`;
}

function digitSpan(lo: number, hi: number): string {
  if (lo === hi) return String(lo);
  if (lo === 0 && hi === 9) return "\\d";
  if (hi === lo + 1) return `[${lo}${hi}]`;
  return `[${lo}-${hi}]`;
}

function anyDigits(count: number): string {
  if (count <= 0) return "";
  if (count === 1) return "\\d";
  if (count === 2) return "\\d\\d";
  return `\\d{${count}}`;
}

function fixedWidthRangeParts(loStr: string, hiStr: string): string[] {
  const len = loStr.length;
  if (len === 1) {
    return [digitSpan(Number(loStr), Number(hiStr))];
  }
  const dLo = Number(loStr[0]);
  const dHi = Number(hiStr[0]);
  const tailLo = loStr.slice(1);
  const tailHi = hiStr.slice(1);

  if (dLo === dHi) {
    const inner = fixedWidthRangeParts(tailLo, tailHi);
    if (inner.length === 1) return [`${dLo}${inner[0]}`];
    const factored = `${dLo}(${inner.join("|")})`;
    const expanded = inner.map((p) => `${dLo}${p}`);
    return factored.length < expanded.join("|").length ? [factored] : expanded;
  }

  const allZeroLo = /^0+$/.test(tailLo);
  const allNineHi = /^9+$/.test(tailHi);
  const parts: string[] = [];

  if (!allZeroLo) {
    const sub = fixedWidthRangeParts(tailLo, "9".repeat(len - 1));
    if (sub.length === 1) {
      parts.push(`${dLo}${sub[0]}`);
    } else {
      const grouped = `${dLo}(${sub.join("|")})`;
      const flat = sub.map((s) => `${dLo}${s}`);
      if (grouped.length < flat.join("|").length) parts.push(grouped);
      else parts.push(...flat);
    }
  }

  const midLo = allZeroLo ? dLo : dLo + 1;
  const midHi = allNineHi ? dHi : dHi - 1;
  if (midLo <= midHi) {
    parts.push(`${digitSpan(midLo, midHi)}${anyDigits(len - 1)}`);
  }

  if (!allNineHi) {
    const sub = fixedWidthRangeParts("0".repeat(len - 1), tailHi);
    if (sub.length === 1) {
      parts.push(`${dHi}${sub[0]}`);
    } else {
      const grouped = `${dHi}(${sub.join("|")})`;
      const flat = sub.map((s) => `${dHi}${s}`);
      if (grouped.length < flat.join("|").length) parts.push(grouped);
      else parts.push(...flat);
    }
  }

  return mergeSharedDigitSuffixes(parts);
}

function mergeSharedDigitSuffixes(parts: string[]): string[] {
  const bySuffix = new Map<string, number[]>();
  const others: string[] = [];
  for (const part of parts) {
    const m = /^(\d)(.+)$/.exec(part);
    if (m) {
      const list = bySuffix.get(m[2]) ?? [];
      list.push(Number(m[1]));
      bySuffix.set(m[2], list);
    } else {
      others.push(part);
    }
  }
  const merged: string[] = [];
  for (const [suffix, digits] of bySuffix) {
    merged.push(`${digitClass(digits)}${suffix}`);
  }
  return [...merged, ...others];
}

export function integerRangeRegex(lo: number, hi: number): string {
  const a = Math.max(0, Math.floor(lo));
  const b = Math.max(a, Math.floor(hi));
  if (a === b) return String(a);

  const parts: string[] = [];
  let cur = a;
  while (cur <= b) {
    const curStr = String(cur);
    const maxForWidth = Math.min(b, 10 ** curStr.length - 1);
    parts.push(...fixedWidthRangeParts(curStr, String(maxForWidth)));
    cur = maxForWidth + 1;
  }

  return parts.join("|");
}

export function minIntegerRegex(minVal: number, maxVal?: number | null): string {
  const lo = Math.max(0, Math.floor(minVal));
  if (maxVal != null && maxVal >= lo) {
    return integerRangeRegex(lo, Math.floor(maxVal));
  }
  const loStr = String(lo);
  const sameWidth = fixedWidthRangeParts(loStr, "9".repeat(loStr.length));
  const wider = anyDigits(loStr.length + 1);
  return [...sameWidth, `${wider}`].join("|");
}

export function decimalRangeRegex(lo: number, hi: number): string {
  const a = Math.max(0, lo);
  const b = Math.max(a, hi);
  if (Number.isInteger(a) && Number.isInteger(b)) {
    return integerRangeRegex(a, b);
  }
  const intLo = Math.floor(a);
  const intHi = Math.floor(b);
  if (intLo === intHi) {
    const decLo = Math.round((a - intLo) * 100);
    const decHi = Math.round((b - intHi) * 100);
    if (decLo === decHi) return formatDecimal(a);
    const aFrac = formatDecimal(a).split(".")[1] ?? "0";
    const bFrac = formatDecimal(b).split(".")[1] ?? "0";
    const width = Math.max(aFrac.length, bFrac.length);
    const pLo = aFrac.padEnd(width, "0");
    const pHi = bFrac.padEnd(width, "0");
    const fracExpr = fixedWidthRangeParts(pLo, pHi).join("|");
    return `${intLo}\\.${wrapIfAlternation(fracExpr)}`;
  }

  const parts: string[] = [];
  const fracStart = Math.round((a - intLo) * 10);
  if (fracStart > 0) {
    parts.push(`${intLo}\\.${digitSpan(Math.min(9, fracStart), 9)}\\d*`);
  } else {
    parts.push(`${intLo}(\\.\\d+)?`);
  }
  const midLo = intLo + 1;
  const midHi = intHi - 1;
  if (midLo <= midHi) {
    parts.push(`${wrapIfAlternation(integerRangeRegex(midLo, midHi))}(\\.\\d+)?`);
  }
  const fracEnd = Math.round((b - intHi) * 10);
  if (fracEnd > 0) {
    parts.push(`${intHi}(\\.0|\\.([0-${Math.min(9, fracEnd)}]\\d*))?`);
  } else {
    parts.push(`${intHi}`);
  }
  return parts.join("|");
}

function formatDecimal(n: number): string {
  return Number(n.toFixed(2)).toString();
}

export function wrapIfAlternation(expr: string): string {
  if (!hasTopLevelPipe(expr)) return expr;
  return `(${expr})`;
}

export function hasTopLevelPipe(expr: string): boolean {
  let depth = 0;
  let inClass = false;
  let escaped = false;
  for (let i = 0; i < expr.length; i++) {
    const c = expr[i];
    if (escaped) {
      escaped = false;
      continue;
    }
    if (c === "\\") {
      escaped = true;
      continue;
    }
    if (inClass) {
      if (c === "]") inClass = false;
      continue;
    }
    if (c === "[") {
      inClass = true;
      continue;
    }
    if (c === "(") depth++;
    else if (c === ")") depth = Math.max(0, depth - 1);
    else if (c === "|" && depth === 0) return true;
  }
  return false;
}
