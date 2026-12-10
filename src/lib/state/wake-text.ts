const WAKE = /^\s*(?:[\p{L}']+[\s,.!]+)?(?:re?\s?ducks?|re?dux|dux|riddick'?s?|redox)\b[\s,.!?:-]*/iu;
// Whisper may spell "Redux" phonetically when it transcribes another language ("Ridaks", "Redüks").
// These also match English words such as "Redis", so only non-English interfaces use them.
const WAKE_PHONETIC = /^\s*(?:[\p{L}']+[\s,.!]+)?(?:re?\s?ducks?|re?dux|dux|riddick'?s?|redox|r[eiı]\s?d[aeiıuü]k?[sx])\b[\s,.!?:-]*/iu;

/** The capture starts 1.5 s before the trigger, so a real call is transcribed with the wake phrase first. */
export function splitWake(text: string, phonetic = false): { heard: boolean; question: string } {
  const wake = phonetic ? WAKE_PHONETIC : WAKE;
  let rest = text.trim();
  let heard = false;
  while (wake.test(rest)) {
    heard = true;
    rest = rest.replace(wake, "").trim();
  }
  return { heard, question: rest.charAt(0).toUpperCase() + rest.slice(1) };
}

const ANY_WAKE = new RegExp(WAKE.source.replace(/^\^/, "\\b"), WAKE.flags);
const ANY_WAKE_PHONETIC = new RegExp(WAKE_PHONETIC.source.replace(/^\^/, "\\b"), WAKE_PHONETIC.flags);

export function shouldLearnWake(text: string, phonetic = false): boolean {
  return !!text.trim() && !(phonetic ? ANY_WAKE_PHONETIC : ANY_WAKE).test(text);
}
