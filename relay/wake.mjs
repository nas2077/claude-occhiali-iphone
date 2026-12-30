// "Hey Claude, ..." said out loud during all-day listening. The rules are shared with the phone: they are in
// ../shared/prompts/rules.mjs.
import { rules } from "./shared.mjs";

export const { DEFAULT_PHRASE, apart, checkPhrase, firstPhrase, onlyCalled, soundOf, syllables } = rules;

// Returns the question to answer ("" if none) and what is left waiting for the next piece.
export const wake = (text, waiting = null, now = Date.now(), phrase = DEFAULT_PHRASE) => rules.wake(text, waiting, now, phrase);
