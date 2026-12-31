// The rules that the desktop relay and Lens without a relay both follow: when the wake phrase was said, what timer
// was asked for, whether a reply is a card, how a translation is taken apart. Words in, words out.
//
// This one file runs unchanged as a module in Node and as a plain script in JavaScriptCore, so it has no `import`
// and no `export`. It leaves everything on `globalThis.GlassesRules`. No clock (the time is passed in), nothing
// random, no files, no network, nothing of Node's or of a browser's, and nothing newer than ES2020.
//
// `load` is given the text of prompts.json once, before anything that makes a prompt. `call` is for Swift: the
// name of a rule and its arguments as JSON in, JSON out. check.mjs holds all of this to vectors.json.

globalThis.GlassesRules = (() => {
"use strict";

// --- the prompts ----------------------------------------------------------------------------------------------

let book = null;

function load(text) {
  book = JSON.parse(text);
}

// The text called `id` with `values` in the places left for them. A value is put in as it is and not looked
// through again. A place with no value is an error: half a prompt is never sent.
function prompt(id, values = {}) {
  if (!book) throw new Error("The prompts are not loaded.");
  if (!Object.keys(book.prompts).includes(id)) throw new Error(`There is no prompt "${id}".`);
  return book.prompts[id].text.replace(/\{\{(>?)([\w.]+)\}\}/g, (_place, other, name) => {
    if (other) return prompt(name, values);
    if (values[name] === undefined || values[name] === null) throw new Error(`Prompt "${id}" was given no "${name}".`);
    return String(values[name]);
  });
}

// The tools that go with "ask.sort", as { name, description, strict, input_schema }.
const tools = () => book.tools.list;

// How many bytes a text is in UTF-8, which is how the glasses count.
function bytes(text) {
  let count = 0;
  for (const one of text) count += one < "\u0080" ? 1 : one < "\u0800" ? 2 : one.length > 1 ? 4 : 3;
  return count;
}

// --- the wake phrase ------------------------------------------------------------------------------------------
// "Hey Claude, ..." said out loud during all-day listening: finds the question in what was heard.
//
// Speech recognition writes the name several ways, so the near-misses count too. A question cut in
// two by the end of a piece of audio is finished from the start of the next piece.
//
// The wearer can choose another phrase (`checkPhrase`). "Hey Claude" keeps the list of mishearings written
// for it by hand; any other phrase is matched by how its words sound and are spelt (`finder`).

const DEFAULT_PHRASE = "Hey Claude";

// In Italian speech recognition writes "ehi", "ei" or "hei", and the name as "Claudio", "Clode", "Clod" or "Klaud".
const CALL = /\b(?:hey|hay|hi|ok|okay|ehi|ei|hei|ehy|okei|occhei)[\s,.!]+(?:claude|claud|clawd|clawed|cloud|icloud|i[\s-]cloud|clod|clode|clodd|cloude|claudio|klaud|klaude|klod|klode)\b[\s,.!?:;-]*/gi;
// All'inizio di quello che si dice, il «hey» detto in fretta diventa «e», «è», «ai», «il», «e i», o sparisce, e i due si attaccano
// («eclod»). Lì vale lo stesso, se il nome è seguito da una pausa: «e Claude, che ore sono» chiama, «e Claude ha detto» no.
// Trovato facendo parlare trenta voci dentro gli occhiali (`tools/prova-voci`).
const DAVANTI = /^[^\p{L}\p{N}]*(?:(?:(?:e|è|é|eh|he|ai|hai|ahi|i|il|a|ah|che)[\s,.!-]+(?:(?:i|il|in|a)[\s,.!-]+)?)?(?:claude|claud|clawd|clod|clode|clodd|cloude|klaud|klaude|klod|klode)|(?:e|è|he)[\s-]*(?:cloud|clou|clog|clot)|(?:e|ei|hey|hei|hi|i)[ck]l(?:o|au|ou)[dt]e?)\s*[,.!?:;-]+\s*/iu;
// L'iPhone in italiano scrive «iCloud» quando sente «Hey Claude», quasi sempre. All'inizio di una frase chiama, se dopo non viene
// quello che si dice di iCloud davvero («iCloud è pieno»).
const ICLOUD = /^[^\p{L}\p{N}]*(?:(?:e|è|ai|a|il|ah|ciao|senti)[\s,.!-]+)?i[\s-]?cloud\b(?!\s+(?:è|e|ha|non|era|sta|drive|foto|pieno|piena|di|del|della|dell|da|dal|per|con|su|si|mi|costa|plus|family|gratis)(?![\p{L}\p{N}]))[\s,.!?:;-]*/iu;
const WAIT_MS = 45000;
const MAX = 400;

const wordCount = (text) => text.split(/\s+/).filter(Boolean).length;
const tidyLine = (text) => text.replace(/\s+/g, " ").trim().slice(0, MAX);

// --- a phrase of the wearer's own -------------------------------------------------------------------------

const PHRASE_MAX = 32;
// One is as good as another in front of a name, as with "Hey Claude".
const GREETINGS = new Set(["hey", "hay", "hi", "ok", "okay", "ehi", "ei", "hei", "ehy", "okei", "ciao", "senti", "ascolta"]);
// Words said all day long. A phrase of nothing else would go off by itself, and none of them, heard in place
// of a word of the phrase, is taken for a mishearing of it.
const COMMON = new Set((
  "a about after again ago all alas almost alone also always am an and another any anyone anything are around as ask at away " +
  "baby back bad be because bed been before best better between big body boy bring but buy by bye call came can car care come " +
  "cool could cut day dad did do does dog done door down each eat else end enough even ever every everyone everything eye " +
  "face family far fast feel few find fine first five folks food for four friend friends from fun funny game gave get girl give go god " +
  "going gone good got great guess guy guys had half hand happy hard has hate have he head hear heard hello help her here hers hey " +
  "hay hi him his hold home honey hope hot house how i idea if in into is it its job just keep kid kids kind knew know last late " +
  "later leave left less let lets life like listed little live long look lot love made make man many may maybe me mean men might " +
  "mind mine miss mix mom money more morning most mother move much music must my name need never new next nice night no nobody " +
  "none not nothing now number of off oh ok okay old on once one only open or other our out over own part people phone place " +
  "play please pretty put question quick quite ran read ready real really right room run said same saw say school see seen she " +
  "should show side sit so some somebody someone something soon sorry sound start stay still stop store stuff such sure take " +
  "talk tell than thank thanks that the their them then there these they thing things think this those though three through time " +
  "to today together told tomorrow tonight too took town try turn two under until up us use very wait walk want was watch water " +
  "way we week well went were what when where which while who whole why will wish with woman women word work world would wow " +
  "wrong yeah year yes yet you young your yours " +
  // The same in Italian.
  "a adesso ai al alla allora altro amico anche ancora andare andiamo anno aspetta bella bello bene buon buona buonasera buongiorno " +
  "buono c casa che chi ci ciao cinque come con cosa così credo da dai dal dalla davvero del della detto devo di dice dico dire dopo dove " +
  "due e è ecco era essere fa facciamo fai fare fatto favore fine forse fuori già giorno giù gli grande grazie guarda ha hai ho i il in invece " +
  "io la le lei lì lo loro lui ma madonna mai male mamma me meglio meno mentre mi mia mio modo molto momento mondo nel nella nessuno niente no noi " +
  "non nostro notte nulla ogni ok oggi ora ore papà parla parte per perché però più poco poi posso prego prima proprio qua qualcosa quale quando " +
  "quanto quasi quella quelle quelli quello questa questo qui ragazzi sai sarà scusa se sei sempre senti senza si sì sia so solo sono sopra sotto " +
  "sta stai stasera stato sto su subito sua suo tanto te tempo ti tra tre tu tua tuo tutti tutto un una uno va vabbè vado vai vedere vedi veramente " +
  "vero via viene voglio voi volta vuoi vuole"
).split(" ").map((word) => word.normalize("NFD").replace(/\p{M}+/gu, "")));

const bareWord = (word) => word.normalize("NFD").replace(/\p{M}+/gu, "").toLowerCase();
const spelt = (word) => word.replace(/(.)\1+/g, "$1");

// About how many syllables: runs of vowels, less a silent e at the end, more where two vowels are said apart.
function syllables(word) {
  const w = bareWord(word);
  if (w === "ok") return 2;
  const runs = (w.match(/[aeiouy]+/g) || []).length;
  const silent = runs > 1 && /[^aeiouy]e$/.test(w) && !/[^aeiouyl]le$/.test(w) ? 1 : 0;
  const apart = (w.match(/(?<=[^tscg])i[aou]|(?<=[^gp])eo|(?<=[^qg])ua|(?<=[^aeiou])y[aeo]/g) || []).length;
  return Math.max(1, runs - silent + apart);
}

// The phrase to use, tidied, or why it cannot be: { phrase } or { reason }.
function checkPhrase(given) {
  const phrase = String(given ?? "").normalize("NFC").replace(/\s+/g, " ").trim();
  // The one it comes with is short of a syllable, and has its own list of mishearings to make up for it.
  if (phrase.toLowerCase() === DEFAULT_PHRASE.toLowerCase()) return { phrase: DEFAULT_PHRASE };
  if (!phrase) return { reason: "Scrivi una frase di 2, 3 o 4 parole." };
  if (phrase.length > PHRASE_MAX) return { reason: `Troppo lunga: al massimo ${PHRASE_MAX} lettere.` };
  const said = phrase.split(" ").map(bareWord);
  if (!said.every((word) => /^[a-z]+$/.test(word))) return { reason: "Solo lettere, senza numeri né segni." };
  if (said.length < 2 || said.length > 4) return { reason: "Servono da 2 a 4 parole." };
  if (said.every((word) => COMMON.has(word))) return { reason: "Sono parole che si dicono sempre. Aggiungi un nome o una parola più rara." };
  if (said.reduce((sum, word) => sum + syllables(word), 0) < 3) return { reason: "Troppo corta per sentirla bene: servono almeno 3 sillabe." };
  return { phrase };
}

// How a word sounds, roughly: its consonants, with those easily taken for each other made the same, and a mark
// for a vowel at either end ("Carla" is not "Carl", "Atlas" is not "tles").
function soundOf(word) {
  let w = spelt(bareWord(word))
    .replace(/^(?:kn|gn|pn)/, "n").replace(/^wr/, "r").replace(/^x/, "s").replace(/^wh/, "w").replace(/mb$/, "m")
    .replace(/tch|ch/g, "j").replace(/sch|sh/g, "s").replace(/ph/g, "f").replace(/th/g, "t").replace(/gh(?=[^aeiouy]|$)/g, "")
    .replace(/dg(?=[eiy])/g, "j").replace(/ck/g, "k").replace(/st(?=en$|le$)/g, "s")
    .replace(/c(?=[eiy])/g, "s").replace(/g(?=[eiy])/g, "j").replace(/qu?/g, "k").replace(/x/g, "ks");
  if (w.length > 3) w = w.replace(/(?<=[^aeiouy])e$/, "");
  const open = /[aeiouy]$/.test(w) ? "*" : "";
  const start = /^[aeiou]/.test(w) ? "*" : "";
  const bones = w.replace(/(?<=.)[hw]/g, "").replace(/(?<=.)y|[aeiou]/g, "")
    .replace(/[cg]/g, "k").replace(/z/g, "s").replace(/v/g, "f").replace(/b/g, "p").replace(/d/g, "t");
  return start + spelt(bones) + open;
}

function apart(a, b) {
  let row = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i += 1) {
    const next = [i];
    for (let j = 1; j <= b.length; j += 1) next[j] = Math.min(next[j - 1] + 1, row[j] + 1, row[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
    row = next;
  }
  return row[b.length];
}

// The name it comes with, in a phrase of the wearer's own ("Okay Claude").
const CLAUDE = new Set(["claude", "claud", "clawd", "clawed", "cloud", "clod", "klaud", "klod"]);

// How far what was heard is from a word of the phrase, in letters, or null when it is another word.
function off(heard, word, greeted) {
  if (heard === word) return 0;
  if (word === "claude" && CLAUDE.has(heard)) return 0;
  if (word.length < 4 || COMMON.has(word) || COMMON.has(heard)) return null;
  const [a, b] = [spelt(heard), spelt(word)];
  const letters = apart(a, b);
  const [x, y] = [soundOf(heard), soundOf(word)];
  // Said the same and written otherwise. With no "hey" in front to set it apart from talk, one letter at most.
  if (x === y) return letters <= (greeted ? Math.max(1, Math.floor(b.length / 3)) : 1) ? letters : null;
  // A consonant misheard inside a longer word. Not at either end, where it makes another word: "listens".
  const near = b.length >= 9 ? 2 : b.length >= 6 ? 1 : 0;
  return letters <= near && x[0] === y[0] && a[a.length - 1] === b[b.length - 1] && apart(x, y) <= 1 ? letters : null;
}

// Where the phrase is said: a function of the text giving [start, end] of the last time, or null.
function finder(phrase) {
  const target = phrase.split(" ").map(bareWord);
  const greeted = GREETINGS.has(target[0]);
  const whole = spelt(target.join(""));
  const rest = spelt(target.slice(1).join(""));

  const same = (heard) => {
    if (heard.length === target.length) {
      let sum = 0;
      for (const [i, word] of target.entries()) {
        const by = i === 0 && greeted ? (GREETINGS.has(heard[0]) ? 0 : null) : off(heard[i], word, greeted);
        if (by === null) return false;
        sum += by;
      }
      return sum <= Math.max(2, Math.floor(phrase.length / 5));
    }
    // Written as one word more or fewer ("jar vis", "heyjarvis"): then the letters have to be the same.
    if (greeted && heard.length > 1 && GREETINGS.has(heard[0])) return spelt(heard.slice(1).join("")) === rest;
    return spelt(heard.join("")) === whole;
  };

  return (text) => {
    const said = [...text.matchAll(/[\p{L}\p{M}\p{N}]+/gu)].map((m) => ({ word: bareWord(m[0]), from: m.index, to: m.index + m[0].length }));
    for (let i = said.length - 1; i >= 0; i -= 1) {
      for (const size of [target.length, target.length + 1, target.length - 1]) {
        const run = said.slice(i, i + size);
        if (!size || run.length < size) continue;
        if (!run.every((one, k) => !k || /^[\s,.!-]+$/.test(text.slice(run[k - 1].to, one.from)))) continue;
        if (same(run.map((one) => one.word))) return [run[0].from, run[run.length - 1].to];
      }
    }
    return null;
  };
}

let made = { phrase: "", find: null };

// The words after the last call in `heard`, or null when there is none.
function after(heard, phrase) {
  if (phrase === DEFAULT_PHRASE) {
    let last = null;
    for (const match of heard.matchAll(CALL)) last = match;
    last = last || DAVANTI.exec(heard) || ICLOUD.exec(heard);
    return last && heard.slice(last.index + last[0].length);
  }
  if (made.phrase !== phrase) made = { phrase, find: finder(phrase) };
  const at = made.find(heard);
  return at && heard.slice(at[1]).replace(/^[\s,.!?:;-]+/, "");
}

// Nothing but the phrase, said once: the wearer calling and stopping for breath.
const onlyCalled = (text, phrase) => {
  const bare = (words) => bareWord(words).replace(/[^\p{L}\p{N}]+/gu, " ").trim();
  return bare(text) === bare(phrase);
};

const SOSPESA = new Set(("a ad al allo alla ai agli alle all da dal dalla dai di del dello della dei degli delle in nel nella nei con per su sul sulla tra fra e o ma che se " +
  "il lo la i gli le un uno una mi ti ci non come quando dove quanto quale the an of to for with and or but in on at from my your is are what when where who how").split(" "));

// `text` is one piece as transcribed; `waiting` is what the piece before left unfinished, or null.
// `phrase` is what calls it, as `checkPhrase` gave it.
// Returns the question to answer ("" if none) and what is left waiting for the next piece.
function wake(text, waiting, now, phrase = DEFAULT_PHRASE) {
  const heard = tidyLine(String(text || ""));
  const said = after(heard, phrase);
  if (said !== null) {
    const rest = tidyLine(said);
    // Only called, or broken off at a word that needs another one after it: the rest is in the next piece.
    // Anything else is answered at once: a piece ends where the wearer stopped talking.
    if (wordCount(rest) < 2 || (wordCount(rest) < 6 && !/[.?!]$/.test(rest) && SOSPESA.has(bareWord(rest.split(" ").slice(-1)[0])))) return { question: "", waiting: { said: rest, at: now } };
    return { question: rest, waiting: null };
  }
  if (waiting && now - waiting.at <= WAIT_MS && heard) {
    const question = tidyLine(`${waiting.said} ${heard}`);
    return { question: wordCount(question) >= 2 ? question : "", waiting: null };
  }
  return { question: "", waiting: null };
}

// The phrase to begin with, before the wearer chooses: "Hey" and the name the assistant goes by, where that will do.
const firstPhrase = (name) => (name === "Claude" ? DEFAULT_PHRASE : checkPhrase(`Hey ${name}`).phrase || "Hey Assistant");

// --- cards ----------------------------------------------------------------------------------------------------
// Cards that come up by themselves: what kind one is, and making one fit the lens.

// The most characters a card may have. The prompt asks for this; `fitCard` sees to it.
const CARD_MAX = 120;

// A card says what it is by how it starts: "To do:" is something someone took on or was asked to
// do, "Remember:" is a time, date or thing to keep in mind, and anything else is an answer, a fact,
// a correction or a question worth asking.
function cardKind(text) {
  const start = String(text || "").trimStart();
  if (/^(to[\s-]?do|task)\s*:/i.test(start)) return "task";
  if (/^(remember|reminder)\s*:/i.test(start)) return "reminder";
  return "card";
}

// A card no longer than `max`, cut where a reader would pause: after the last whole sentence that
// fits, else before the last clause mark, else between two words. Never in the middle of a word.
function fitCard(text, max = CARD_MAX) {
  const card = String(text || "").replace(/\s+/g, " ").trim();
  if (card.length <= max) return card;
  // One character more than fits, so a word or sentence that ends exactly at the limit is seen to end.
  const head = card.slice(0, max + 1);
  const least = Math.floor(max / 2);
  let sentence = -1;
  for (const match of head.matchAll(/[.!?](?=\s)/g)) sentence = match.index;
  if (sentence >= least) return head.slice(0, sentence + 1);
  let clause = -1;
  for (const match of head.matchAll(/[;,:](?=\s)|\s[-\u2013\u2014](?=\s)/g)) clause = match.index;
  if (clause >= least) return head.slice(0, clause).trimEnd();
  const space = head.lastIndexOf(" ");
  // One unbroken run of letters longer than the lens is wide: there is nowhere good to cut it.
  if (space <= 0) return card.slice(0, max);
  return head.slice(0, space).replace(/[\s,;:\u2013\u2014-]+$/, "");
}

// The model had nothing to say: NONE, or no words at all.
const isNone = (text) => /^\s*(none\.?)?\s*$/i.test(String(text ?? ""));

// What a card is waiting to have looked up ("LOOKUP: ..."), or "" when the reply is not that.
const lookupIn = (text) => (/^LOOKUP:\s*(.+)/is.exec(String(text ?? ""))?.[1] ?? "").replace(/\s+/g, " ").trim().slice(0, 200);

// What goes with the card rules: the words of the cards shown so far, the queries being looked up now, and the
// lines heard, the new one last, each with who said it in front where that is known.
function cardMaterial({ shown = [], looking = [], lines }) {
  const list = (items) => items.map((item) => "- " + item).join("\n");
  return prompt("cards.user", {
    shown: list(shown.slice(-8)) || "(none yet)",
    looking: looking.length ? prompt("cards.looking", { queries: list(looking) }) : "",
    earlier: lines.slice(0, -1).join("\n") || "(nothing earlier)",
    line: lines[lines.length - 1],
  });
}

// --- timers ---------------------------------------------------------------------------------------------------
// A timer asked for out loud: "set a timer for ten minutes", "timer 3 minutes pasta", "cancel the timer".
// Nothing here calls anyone or keeps anything: it is given the words and says what timer they ask for, so
// the phone, which runs the timer, can be told. Plain words only, so no question is taken for a timer.

const TIMER_MAX = 86400; // seconds: a timer ends within a day
const LABEL_MAX = 24;

const ONES = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve",
  "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
const TENS = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
const UNITS = new Map([
  ...["s", "sec", "secs", "second", "seconds"].map((word) => [word, 1]),
  ...["m", "min", "mins", "minute", "minutes"].map((word) => [word, 60]),
  ...["h", "hr", "hrs", "hour", "hours"].map((word) => [word, 3600]),
]);
// Words that say a timer is wanted, or join its parts, and so are not what it is for.
const FILLER = new Set(("set start create make put give me run begin add a an another the timer timers for of to on called " +
  "named labeled labelled my please now and with countdown new from in at it is that").split(" "));

// The words alone, lower case: "Set a 10-minute timer, please." is set a 10 minute timer please.
function timerWords(said) {
  return String(said ?? "").toLowerCase().replace(/[’`]/g, "'")
    .replace(/(\d)([a-z])/g, "$1 $2").replace(/([a-z])(\d)/g, "$1 $2")
    .replace(/(\d),(?=\d{3}\b)/g, "$1")
    .replace(/[^a-z0-9.' ]+/g, " ").replace(/\.(?!\d)/g, " ").replace(/'s\b/g, "")
    .split(/\s+/).filter(Boolean);
}

// A number at `at`: [value, words taken], or null. Digits, "twenty five", "sixty", and "a"/"an" for one.
function numberAt(words, at) {
  const word = words[at];
  if (/^\d+(\.\d+)?$/.test(word)) return [Number(word), 1];
  if (word === "a" || word === "an") return [1, 1];
  const ones = ONES.indexOf(word);
  if (ones >= 0) return [ones, 1];
  const tens = TENS.indexOf(word);
  if (tens < 2) return null;
  const more = ONES.indexOf(words[at + 1]);
  return more >= 1 && more <= 9 ? [tens * 10 + more, 2] : [tens * 10, 1];
}

const andAHalf = (words, at) => words[at] === "and" && words[at + 1] === "a" && words[at + 2] === "half";

// One part of a length of time at `at`: [seconds, words taken], or null. "ten minutes", "half an hour",
// "a minute and a half", "two and a half hours", "a quarter of an hour".
function partAt(words, at) {
  const part = { half: 0.5, quarter: 0.25 }[words[at]];
  if (part) {
    let next = at + 1;
    if (words[next] === "of") next += 1;
    if (words[next] === "a" || words[next] === "an") next += 1;
    const unit = UNITS.get(words[next]);
    return unit ? [part * unit, next + 1 - at] : null;
  }
  const number = numberAt(words, at);
  if (!number) return null;
  let [value, taken] = number;
  // "a half hour", "a quarter of an hour".
  if ((words[at] === "a" || words[at] === "an") && (words[at + 1] === "half" || words[at + 1] === "quarter")) {
    const rest = partAt(words, at + 1);
    return rest ? [rest[0], rest[1] + 1] : null;
  }
  if (andAHalf(words, at + taken)) {
    value += 0.5;
    taken += 3;
  }
  const unit = UNITS.get(words[at + taken]);
  if (!unit) return null;
  taken += 1;
  if (andAHalf(words, at + taken)) {
    value += 0.5;
    taken += 3;
  }
  return [value * unit, taken];
}

// The first length of time in the words: { seconds, from, to } with the words it took, or null.
function lengthIn(words) {
  for (let from = 0; from < words.length; from++) {
    let part = partAt(words, from);
    if (!part) continue;
    let seconds = 0;
    let to = from;
    while (part) {
      seconds += part[0];
      to += part[1];
      const joined = words[to] === "and" ? 1 : 0;
      part = partAt(words, to + joined);
      if (part) to += joined;
    }
    return { seconds: Math.round(seconds), from, to };
  }
  return null;
}

// "10 minutes", "1 hour 30 minutes", "1 minute 30 seconds", as it is said back.
function lengthSaid(seconds) {
  const parts = [[Math.floor(seconds / 3600), "hour"], [Math.floor(seconds / 60) % 60, "minute"], [seconds % 60, "second"]];
  return parts.filter(([count]) => count > 0).map(([count, unit]) => `${count} ${unit}${count === 1 ? "" : "s"}`).join(" ");
}

const labelOf = (words) => words.filter((word) => !FILLER.has(word)).join(" ").slice(0, LABEL_MAX).trim();
const named = (label) => (label ? label[0].toUpperCase() + label.slice(1) + " timer" : "Timer");

// --- the same in Italian: "metti un timer di dieci minuti", "timer pasta 9 minuti", "ferma il timer".

const UNITA = new Map([...["s", "sec", "secondo", "secondi"].map((w) => [w, 1]), ...["m", "min", "minuto", "minuti", "minutino"].map((w) => [w, 60]), ...["h", "ora", "ore", "oretta"].map((w) => [w, 3600])]);
const NUMERI = new Map(("zero uno due tre quattro cinque sei sette otto nove dieci undici dodici tredici quattordici quindici sedici " +
  "diciassette diciotto diciannove").split(" ").map((w, i) => [w, i]));
for (const [i, tens] of ["venti", "trenta", "quaranta", "cinquanta", "sessanta", "settanta", "ottanta", "novanta"].entries()) {
  NUMERI.set(tens, 20 + i * 10);
  for (const [k, ones] of "uno due tre quattro cinque sei sette otto nove".split(" ").entries()) {
    NUMERI.set((ones === "uno" || ones === "otto" ? tens.slice(0, -1) : tens) + ones, 21 + i * 10 + k);
  }
}
for (const w of ["un", "una", "un'"]) NUMERI.set(w, 1);
const RIEMPITIVO = new Set(("un una uno il lo la i gli le di da per tra fra a al alla del della dei con e mi ci me metti mettimi mettere mettermi imposta impostami impostare impostarmi avvia avviami avviare fai fammi far farmi " +
  "partire parti crea creami dammi dai lancia segna timer cronometro conto rovescia minuti favore grazie adesso ora subito nuovo altro chiamato che si chiama").split(" "));

const parole = (said) => String(said ?? "").toLowerCase().normalize("NFC").replace(/[’`]/g, "'")
  .replace(/mezz'\s*ora|mezzora/g, "mezza ora").replace(/un'\s*/g, "una ").replace(/quarto d'\s*ora/g, "15 minuti").replace(/tre quarti d'\s*ora/g, "45 minuti")
  .replace(/\b(?:un|1) 15 minuti/g, "15 minuti").replace(/(\d)([a-z])/g, "$1 $2").replace(/(\d),(\d)/g, "$1.$2")
  .replace(/[^\p{L}0-9.' ]+/gu, " ").replace(/\.(?!\d)/g, " ").split(/\s+/).filter(Boolean).map((w) => w.normalize("NFD").replace(/\p{M}+/gu, ""));

// The first length of time in the words, as `lengthIn`: "un'ora e mezza", "due minuti e trenta secondi", "mezz'ora".
function durataIn(words) {
  const numero = (w) => (/^\d+(\.\d+)?$/.test(w ?? "") ? Number(w) : NUMERI.get(w));
  const parte = (at) => {
    if (words[at] === "mezza" && UNITA.has(words[at + 1])) return [UNITA.get(words[at + 1]) / 2, 2, 0];
    const n = numero(words[at]);
    const unit = UNITA.get(words[at + 1]);
    if (n === undefined || !unit) return null;
    return words[at + 2] === "e" && /^mezz[oa]$/.test(words[at + 3] ?? "") ? [(n + 0.5) * unit, 4, unit] : [n * unit, 2, unit];
  };
  for (let from = 0; from < words.length; from += 1) {
    let one = parte(from);
    if (!one) continue;
    let [seconds, to, unit] = [one[0], from + one[1], one[2]];
    for (;;) {
      const next = to + (words[to] === "e" ? 1 : 0);
      one = parte(next);
      if (one) {
        [seconds, to, unit] = [seconds + one[0], next + one[1], one[2]];
      } else if (words[to] === "e" && unit > 1 && numero(words[to + 1]) !== undefined && !UNITA.has(words[to + 2])) {
        // "un'ora e venti", "due minuti e trenta": the smaller unit goes without saying.
        return { seconds: Math.round(seconds + (numero(words[to + 1]) * unit) / 60), from, to: to + 2 };
      } else return { seconds: Math.round(seconds), from, to };
    }
  }
  return null;
}

function durataDetta(seconds) {
  const parts = [[Math.floor(seconds / 3600), "ora", "ore"], [Math.floor(seconds / 60) % 60, "minuto", "minuti"], [seconds % 60, "secondo", "secondi"]];
  return parts.filter(([count]) => count > 0).map(([count, one, many]) => `${count} ${count === 1 ? one : many}`).join(" e ");
}

// Null when the words are no Italian asking for a timer.
function timerDetto(said) {
  let words = parole(said);
  while (["ehi", "ok", "allora", "senti", "per", "favore", "puoi", "potresti", "mi"].includes(words[0])) words = words.slice(1);
  const timer = words.findIndex((word) => word === "timer" || word === "timers");
  if (timer < 0) return null;
  const detto = (label) => (label ? `Timer ${label}` : "Timer");
  const nome = (some) => some.filter((word) => !RIEMPITIVO.has(word)).join(" ").slice(0, LABEL_MAX).trim();
  if (/^(?:annulla\w*|ferma\w*|cancella\w*|togli\w*|elimina\w*|spegni\w*|stoppa\w*|blocca\w*|interrompi\w*)$/.test(words[0])) {
    const all = words.includes("tutti");
    const label = all ? "" : nome(words.slice(1));
    return { answer: all ? "Tutti i timer annullati." : `${detto(label)} annullato.`, timer: { cancel: true, label, all } };
  }
  const length = durataIn(words);
  const telling = /^(?:mett\w+|impost\w+|avvi\w+|fai|far|fammi|farmi|crea\w*|dammi|darmi|lanci\w+|segn\w+|nuovo|parti)$/.test(words[0]) || (timer <= 1 && length) || (length && length.from === 0);
  if (!telling) return null;
  if (!length) return words.some((w) => UNITA.has(w)) || /^(?:metti|imposta|avvia|fai|fammi|crea|dammi|lancia|nuovo)/.test(words[0]) && !UNITS.has(words[words.length - 1]) ? { answer: "Di quanto? Per esempio: timer di dieci minuti." } : null;
  if (length.seconds < 1 || length.seconds >= TIMER_MAX) return { answer: "Un timer dura al massimo un giorno." };
  const label = nome([...words.slice(0, length.from), ...words.slice(length.to)]);
  return { answer: `${detto(label)}: ${durataDetta(length.seconds)}.`, timer: { seconds: length.seconds, label } };
}

// --- a trip asked for out loud ----------------------------------------------------------------------------------
// "portami in via del Carroccio", "naviga fino a piazza Gae Aulenti a piedi", "ferma la navigazione".
// { meta, mezzo? } to go, { ferma: true } to stop, or null. It starts at once, so only plain orders count.

const VERSO = "(?:(?:verso|fino|per|da|in|a|ad|al|allo|alla|ai|agli|alle|nel|nello|nella|dal|dallo|dalla|dai|dagli|dalle)\\s+|(?:all|nell|dall)'\\s*)+";
const LUOGO = "(?:via|viale|piazza|piazzale|corso|largo|vicolo|strada|alzaia|ripa|galleria|stazione|aeroporto|ospedale|casa)\\b";
const PORTAMI = new RegExp("^(?:portami|portarmi|mi porti|accompagnami|guidami|guidarmi|naviga|navigare|vai|fammi arrivare|dammi (?:le )?indicazioni|indicazioni(?: stradali)?|mostrami la strada|" +
  "(?:avvia|inizia|comincia|fai partire|metti)(?: la)? navigazione|(?:imposta|metti)(?: la)? destinazione)\\s+" + VERSO + "(.+)$", "i");
const CIVADO = new RegExp("^(?:andiamo|voglio andare|vorrei andare|devo andare|come (?:ci )?arrivo|come vado|come si arriva|come si va|la strada)\\s+" + VERSO + "(" + LUOGO + ".*)$", "i");
const FERMA = /^(?:ferma|annulla|chiudi|interrompi|termina|spegni|stoppa|stop|basta)(?:\s+(?:con\s+)?(?:la|alla|le|alle|il))?\s+(?:navigazione|indicazioni|percorso|navigatore)\b/i;

function viaggioDetto(said) {
  let text = String(said ?? "").normalize("NFC").replace(/[’`]/g, "'").replace(/\s+/g, " ").trim().replace(/[\s.!?,;]+$/, "");
  text = text.replace(/^(?:(?:ehi|ok|okay|allora|senti|dai|claude|per favore|puoi|potresti|adesso|ora)[\s,]+)+/i, "").replace(/[\s,]+(?:per favore|grazie|subito|adesso)$/i, "");
  if (FERMA.test(text)) return { ferma: true };
  let mezzo;
  const con = /[\s,]+(?:(in bici|in bicicletta|con la bici|pedalando)|(a piedi|camminando)|(in macchina|in auto|con la macchina|guidando))$/i.exec(text);
  if (con) {
    mezzo = con[1] ? "bici" : con[2] ? "piedi" : "auto";
    text = text.slice(0, con.index);
  }
  const meta = (PORTAMI.exec(text) ?? CIVADO.exec(text))?.[1]?.trim();
  return meta && meta.length > 1 ? { meta: meta.slice(0, 120), ...(mezzo ? { mezzo } : {}) } : null;
}

// What timer the words ask for, or null when they ask for none. One of:
//   { answer, timer: { seconds, label } }   start one; `label` is what it is for, or ""
//   { answer, timer: { cancel: true, label, all } }   stop the one called `label`, every one, or the only one
//   { answer }   a timer was asked for but not one that can be set; the answer says why
function timerSaid(said) {
  const detto = timerDetto(said);
  if (detto) return detto;
  let words = timerWords(said);
  // "Hey", "please", "can you": the same openings a thing to keep may have.
  while (["hey", "ok", "okay", "so", "and", "um", "uh", "please"].includes(words[0])) words = words.slice(1);
  if (["can", "could", "would", "will"].includes(words[0]) && words[1] === "you") words = words.slice(2);
  if (words[0] === "please") words = words.slice(1);
  const timer = words.findIndex((word) => word === "timer" || word === "timers");
  if (timer < 0) return null;

  if (["cancel", "stop", "clear", "delete", "remove", "end", "kill", "dismiss"].includes(words[0])) {
    const all = words[timer] === "timers" || words.slice(1, timer).some((word) => word === "all" || word === "every");
    const label = all ? "" : labelOf(words.slice(1).filter((word) => word !== "all"));
    return { answer: all ? "Timers cancelled." : `${named(label)} cancelled.`, timer: { cancel: true, label, all } };
  }

  const length = lengthIn(words);
  // Told to set one, or the words begin with the timer itself: "timer 3 minutes", "ten minute timer".
  const telling = ["set", "start", "create", "make", "put", "give", "run", "begin", "add", "new"].includes(words[0]) ||
    timer === 0 || (length && length.from === 0 && length.to >= timer - 1) || (words[0] === "another" && timer <= 2);
  if (!telling) return null;
  if (!length) return { answer: "For how long? Say: set a timer for ten minutes." };
  if (length.seconds < 1 || length.seconds >= TIMER_MAX) return { answer: "A timer can run for up to a day." };
  const label = labelOf([...words.slice(0, length.from), ...words.slice(length.to)]);
  return { answer: `${named(label)} set for ${lengthSaid(length.seconds)}.`, timer: { seconds: length.seconds, label } };
}

// --- times, things to keep and answers ------------------------------------------------------------------------
const ANSWER_MAX = 240; // bytes: the glasses' lastAnswer field holds this many

// Written out here and not by the engine: Node and iOS do not promise the same words for the same locale.
const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const two = (n) => String(n).padStart(2, "0");
const bad = (date) => Number.isNaN(date.getTime());
const weekday = (date) => (bad(date) ? "Invalid Date" : DAYS[date.getDay()]);
const monthDay = (date) => (bad(date) ? "Invalid Date" : `${MONTHS[date.getMonth()]} ${date.getDate()}`);
const time = (date) => (bad(date) ? "Invalid Date" : `${date.getHours() % 12 || 12}:${two(date.getMinutes())} ${date.getHours() < 12 ? "AM" : "PM"}`);
const midnight = (value) => new Date(value).setHours(0, 0, 0, 0);
const daysApart = (a, b) => Math.round((midnight(a) - midnight(b)) / 86400000);

// When something was said, short enough to end an answer with: "Tue 2:14 PM" within the last week, and
// "Dec 12 2:14 PM" before that, where a weekday alone would no longer say which.
function shortWhen(iso, now) {
  const at = new Date(iso);
  const ago = daysApart(now, at);
  const day = ago >= 0 && ago < 7
    ? weekday(at)
    : monthDay(at);
  return `${day} ${time(at)}`;
}

// When something falls due, as the confirmation says it: "today 4:00 PM", "tomorrow 9:00 AM", "Fri 9:00 AM".
function dueSaid(iso, now) {
  const at = new Date(iso);
  const ahead = daysApart(at, now);
  const day = ahead === 0 ? "today" : ahead === 1 ? "tomorrow"
    : ahead > 1 && ahead < 7 ? weekday(at)
    : monthDay(at);
  return `${day} ${time(at)}`;
}

// The time and the days around it, written out, so nobody has to work out which date "Tuesday" was.
function nowWords(now) {
  const day = (offset) => {
    const d = new Date(now);
    d.setDate(d.getDate() + offset);
    const iso = `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
    return `${weekday(d)} ${iso}`;
  };
  const days = (offsets) => offsets.map(day).join(", ");
  return `It is ${time(new Date(now))} on ${day(0)}, local time. The days before: ${days([-1, -2, -3, -4, -5, -6, -7])}. ` +
    `The days ahead: ${days([1, 2, 3, 4, 5, 6, 7])}.`;
}

// Whether the wearer plainly told it to keep something, as against asking something. Only these openings
// count, so a question is never put on the list by accident: "remember when we ...?" is a question.
function isCapture(said) {
  let text = String(said ?? "").trim().toLowerCase().replace(/[’`]/g, "'");
  const polite = /^(?:(?:hey|ok|okay|so|and|um|uh|please)[,.]?\s+)*(?:(?:can|could|would|will) you\s+(?:please\s+)?|i need you to\s+|i want you to\s+)?(?:please\s+)?/.exec(text)[0];
  const asked = /\b(?:can|could|would|will) you\b/.test(polite);
  text = text.slice(polite.length);
  if (text.endsWith("?") && !asked) return false;
  if (/^remember\b/.test(text)) {
    return !/^remember[,:]?\s+(?:when|what|who|whom|whose|where|why|how|if|whether|which|the time|that time|the day|that day|the last time)\b/.test(text) &&
      /^remember[,:]?\s+\S/.test(text);
  }
  return /^(?:note|make a note|take a note|note down|jot down|write down)\b[,:]?\s+\S/.test(text) ||
    /^remind me\b/.test(text) ||
    /^don't let me forget\b/.test(text) ||
    /^(?:set|create|make|add) (?:a |an |me a )?(?:reminder|to-?do|to do|task)\b/.test(text) ||
    /^(?:add|put)\b.+\b(?:to|on|onto) (?:my|the) (?:to-?do |to do |task )?list\b/.test(text) ||
    /^(?:to-?do|to do|new to-?do|new task)\b[,:]?\s+\S/.test(text);
}

// A model now and then thinks aloud inside a pair of tags before it answers. That is not for the lens: what is
// between a pair of tags goes, and so does a tag left standing alone at the start.
function withoutAsides(text) {
  return String(text ?? "")
    .replace(/<([a-z][\w-]*)>[\s\S]*?<\/\1>/gi, " ")
    .replace(/^\s*<\/?[a-z][\w-]*>/i, "")
    .trim();
}

// An answer that fits the glasses: at most `max` bytes, cut at a word, keeping the "(Tue 2:14 PM)" it ends with.
function fitAnswer(text, max = ANSWER_MAX) {
  const whole = String(text ?? "").replace(/\s+/g, " ").trim();
  if (bytes(whole) <= max) return whole;
  const tail = /\s*(\([^()]{3,24}\))$/.exec(whole);
  const end = tail ? " " + tail[1] : "";
  const body = tail ? whole.slice(0, tail.index) : whole;
  const room = max - bytes(end) - 3;
  let kept = "";
  let size = 0;
  for (const character of body) {
    const next = bytes(character);
    if (size + next > room) break;
    kept += character;
    size += next;
  }
  const word = kept.lastIndexOf(" ");
  return (word > room / 2 ? kept.slice(0, word) : kept).replace(/[\s,;:.]+$/, "") + "…" + end;
}

// A moment as the phone reads it: ISO 8601 in UTC, without the thousandths.
const stamp = (value) => new Date(value).toISOString().replace(/\.\d{3}Z$/, "Z");

// --- a question sorted, and things to keep --------------------------------------------------------------------

const clean = (value, max) => String(value ?? "").replace(/\s+/g, " ").trim().slice(0, max);

// Which of the four a question is, from the tools the model called for it ([{ name, input }], empty when it
// called none): { kind: "general" }, { kind: "keep", input }, { kind: "memory", input } or { kind: "web", query }.
function sortedAs(calls, question) {
  const called = (name) => calls.find((call) => call.name === name)?.input;
  // Kept only when the wearer's own words asked for it, whatever was made of them.
  if (called("add_todo") && isCapture(question)) return { kind: "keep", input: called("add_todo") };
  if (called("recall")) return { kind: "memory", input: called("recall") };
  if (called("look_up")) return { kind: "web", query: clean(called("look_up").query, 200) };
  // Told to keep something by words that do not say so: it is a question about what was heard.
  if (called("add_todo")) return { kind: "memory", input: {} };
  return { kind: "general" };
}

// What add_todo was given, as { title, due }: `due` in UTC, or null. A time with no offset is local time.
function todoOf(input) {
  const at = typeof input?.due === "string" && input.due.trim() ? Date.parse(input.due.trim()) : NaN;
  return { title: clean(input?.title, 80), due: Number.isNaN(at) ? null : stamp(at) };
}

// How it is said back once it is on the list.
const todoSaid = ({ title, due }, now) => fitAnswer(`Added: ${title}${due ? ` (${dueSaid(due, now)})` : ""}`);

// The reply to the reminder prompt, as { title, due }, `due` as it was written or null and `title` "" when there
// is nothing to keep. Null when the reply cannot be read.
function reminderIn(text) {
  let found;
  try {
    found = JSON.parse(text.slice(text.indexOf("{"), text.lastIndexOf("}") + 1));
  } catch {
    return null;
  }
  return { title: clean(found.title, 80), due: typeof found.due === "string" && !Number.isNaN(Date.parse(found.due)) ? found.due : null };
}

// Local time with its offset, as the reminder prompt gives it: "2026-03-12T11:04:05-04:00".
function localStamp(now) {
  const date = new Date(now);
  const offset = -date.getTimezoneOffset();
  return new Date(date.getTime() + offset * 60000).toISOString().slice(0, 19) +
    (offset < 0 ? "-" : "+") + two(Math.floor(Math.abs(offset) / 60)) + ":" + two(Math.abs(offset) % 60);
}

// What goes with the reminder prompt: the line to make one of, and the time now.
const reminderMaterial = (note, now) => prompt("reminder.user", {
  local: localStamp(now), note,
  weekday: ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"][new Date(now).getDay()],
});

// Where the wearer is and the weather there, to go after a question. `weather` is { place, temperature, unit,
// condition, high, low }: `place` and `condition` may be "", `high` and `low` null.
const whereSaid = ({ place, temperature, unit, condition, high, low }) => prompt("where", {
  place: place ? prompt("where.place", { place }) : "", temperature, unit,
  condition: condition ? `, ${condition}` : "", range: high !== null && low !== null ? `, high ${high} low ${low}` : "",
});

// --- whose voice, by loudness ---------------------------------------------------------------------------------
// Measured in use: a sentence of somebody else's comes out at 0.00, the wearer's at 0.5 to 0.85 (the pauses in
// a sentence keep it under 1), and 0.1 to 0.5 is a mix of the two. Frames are 20 ms each.
const OWN = {
  wearer: 0.5,       // this much of a sentence marked, and it is the wearer's
  other: 0.08,       // no more than this, and it is not
  frames: 50,        // of at least this many frames (a second) either way
  teach: 0.6,        // this much marked for the wearer's voiceprint to be learnt from it
  teachFrames: 150,  // and at least this many frames (three seconds)
};

// Whose a sentence is by its marks (an `ownShare`): "wearer", "other", or "unsure" when it is too short or
// neither plainly.
function ownVerdict(share) {
  if (!share || !(share.frames >= OWN.frames)) return "unsure";
  const part = share.own / share.frames;
  return part >= OWN.wearer ? "wearer" : part <= OWN.other ? "other" : "unsure";
}

// --- how to say it --------------------------------------------------------------------------------------------
// In a conversation both ways, what the wearer says in English comes back in the other language with how to say
// it: a respelling an American reads aloud at a glance. The glasses' font draws Latin letters (ä, ß and ñ among
// them) and no Devanagari, so German and Spanish are shown with the respelling under them, and Hindi and Marathi
// as the respelling with what it means under it.

// The languages a conversation can be held in besides English, and what each is written in.
const SAID = {
  de: { name: "German", script: "the Latin alphabet with ä, ö, ü and ß", drawn: true },
  es: { name: "Spanish", script: "the Latin alphabet with its accents, ñ, ¿ and ¡", drawn: true },
  hi: { name: "Hindi", script: "Devanagari", drawn: false },
  mr: { name: "Marathi", script: "Devanagari", drawn: false },
};

// "hi-en" is a conversation in Hindi and English: "hi". "" for anything else.
const pairOf = (from) => /^(de|es|hi|mr)-en$/.exec(String(from ?? ""))?.[1] || "";

// How "say" is to be written: a language's own way, or the general one.
const SCHEME = {
  de: () => prompt("say.scheme.de"), es: () => prompt("say.scheme.es"), hi: () => prompt("say.scheme.hi"), mr: () => prompt("say.scheme.mr"),
};
const APART = { hi: () => prompt("say.apart.hi"), mr: () => prompt("say.apart.mr") };
const schemeOf = (code) => (Object.keys(SCHEME).includes(code) ? SCHEME[code]() : prompt("say.scheme.other"));
const apartOf = (code) => (Object.keys(APART).includes(code) ? APART[code]() : "");

// What the model is told for a finished sentence in a conversation between `language` and English.
function sayRules(language) {
  const { name, script } = SAID[language];
  return prompt("say", { code: language, language: name, script, scheme: schemeOf(language), apart: apartOf(language) });
}

// --- any language, both ways ----------------------------------------------------------------------------------
// Left to itself the relay works out the pair: the other person's language is learnt from what they say, and
// what the wearer then says in English comes back in it. The wearer can also name it aloud.

// What Whisper and Claude call each language, by its English name. English is not one: it is always the other half.
const TONGUES = {
  afrikaans: "af", albanian: "sq", amharic: "am", arabic: "ar", armenian: "hy", bengali: "bn", bulgarian: "bg",
  burmese: "my", cantonese: "yue", catalan: "ca", chinese: "zh", croatian: "hr", czech: "cs", danish: "da",
  dutch: "nl", estonian: "et", farsi: "fa", filipino: "tl", finnish: "fi", french: "fr", georgian: "ka",
  german: "de", greek: "el", gujarati: "gu", hebrew: "he", hindi: "hi", hungarian: "hu", icelandic: "is",
  indonesian: "id", italian: "it", japanese: "ja", kannada: "kn", khmer: "km", korean: "ko", lao: "lo",
  latvian: "lv", lithuanian: "lt", malay: "ms", malayalam: "ml", mandarin: "zh", marathi: "mr", nepali: "ne",
  norwegian: "no", persian: "fa", polish: "pl", portuguese: "pt", punjabi: "pa", romanian: "ro", russian: "ru",
  serbian: "sr", slovak: "sk", slovenian: "sl", spanish: "es", swahili: "sw", swedish: "sv", tagalog: "tl",
  tamil: "ta", telugu: "te", thai: "th", turkish: "tr", ukrainian: "uk", urdu: "ur", vietnamese: "vi", welsh: "cy",
};
const NAMES = Object.keys(TONGUES).sort((a, b) => b.length - a.length).join("|");
const capital = (name) => name.charAt(0).toUpperCase() + name.slice(1).toLowerCase();
const tongue = (name) => ({ code: TONGUES[name.toLowerCase()], name: capital(name) });

// The wearer naming the language aloud: "in German", "to Spanish", "Marathi", "translate into Polish", and in
// one go "say it in German: where is the station". Gives { tongue: { code, name }, rest } with `rest` the
// sentence to render, "" when there is none; null when the line is anything else.
function toldTongue(heard) {
  const line = String(heard ?? "").replace(/\s+/g, " ").trim();
  const alone = new RegExp(
    `^(?:(?:please|okay|ok)[, ]+)?(?:(?:translate|say|speak|switch|change)(?: (?:it|this|that))? )?(?:(?:in|to|into) )?(${NAMES})(?:,? please)?[.!?]*$`, "i",
  ).exec(line);
  if (alone) return { tongue: tongue(alone[1]), rest: "" };
  const withIt =
    new RegExp(`^(?:please )?(?:say|translate)(?: (?:it|this|that))? (?:in|to|into) (${NAMES})\\s*[:,;.-]?\\s+(\\S.*)$`, "i").exec(line) ||
    new RegExp(`^(?:in|to|into) (${NAMES})\\s*[:,;-]\\s*(\\S.*)$`, "i").exec(line);
  return withIt ? { tongue: tongue(withIt[1]), rest: withIt[2].trim() } : null;
}

// Which language a line was in, from what Claude made of its words and script (`code`, `name`): preferred to
// Whisper's label, which is a guess from the sound. Marathi called Hindi, or Hindi called Marathi, is put right
// by the words only one of them has.
function seenTongue(code, name, heard) {
  let seen = String(code ?? "").toLowerCase();
  if (!/^[a-z]{2,3}$/.test(seen) || seen === "en") return null;
  let called = String(name ?? "").trim();
  if ((seen === "hi" || seen === "mr") && wrongTongue(heard, seen)) {
    seen = seen === "hi" ? "mr" : "hi";
    called = "";
  }
  const listed = Object.keys(TONGUES).find((one) => TONGUES[one] === seen);
  return { code: seen, name: /^[A-Za-z][A-Za-z ()-]{1,30}$/.test(called) ? capital(called) : listed ? capital(listed) : seen.toUpperCase() };
}

// Enough of a sentence to trust what language it was in: a second and a half, and more than a word or two.
const enoughSaid = (heard, seconds) => seconds >= 1.5 && (String(heard ?? "").match(/\p{L}/gu) || []).length >= 8;

const TONGUE_KEPT = 600000;   // ten quiet minutes, and the conversation's language is forgotten

// The conversation's other language, kept in `state` as { tongue, rival, at }. `seen` is the language of a
// sentence somebody said (a `seenTongue`), `enough` whether there was enough of it to go by. The first one
// heard is taken; after that another is taken only when it is heard twice running, so one sentence misheard
// does not change it. Returns whether the language changed.
function learnTongue(state, seen, enough, now) {
  if (now - (state.at || 0) > TONGUE_KEPT) {
    state.tongue = null;
    state.rival = null;
  }
  state.at = now;
  if (!seen || !enough) return false;
  if (!state.tongue) {
    state.tongue = seen;
    state.rival = null;
    return true;
  }
  if (state.tongue.code === seen.code) {
    state.rival = null;
    return false;
  }
  if (state.rival?.code !== seen.code) {
    state.rival = { code: seen.code, times: 1 };
    return false;
  }
  state.tongue = seen;
  state.rival = null;
  return true;
}

// What the model is told for a finished sentence when the pair is worked out as it goes. `other` is the
// conversation's other language as { code, name }, or null while it is not known.
function autoRules(other) {
  return prompt("say.auto", {
    english: other
      ? prompt("say.auto.known", { language: other.name, scheme: schemeOf(other.code), apart: apartOf(other.code) })
      : prompt("say.auto.unknown"),
  });
}

// What the model is told to translate without how to say it: both ways between `language` (one of SAID) and
// English, or into English from whatever it is when `language` is "".
function translateRules(language) {
  if (!language) return prompt("translate");
  const { name, script, drawn } = SAID[language];
  return prompt("translate.both", { language: name, written: drawn ? "" : prompt("translate.written", { script }) });
}

// The end of every one of them. `json` is whether the reply is to be JSON (sayRules, autoRules).
const translateRest = (json) => prompt("translate.rest", { nothing: json ? prompt("say.nothing") : prompt("translate.nothing") });

// What goes with it: the new line, and the ones before it.
const translateMaterial = (earlier, line) =>
  prompt("translate.user", { earlier: earlier.length ? prompt("translate.earlier", { lines: earlier.join("\n") }) : "", line });

// Whether the glasses can show it as written. Lens sends them plain and accented Latin letters and nothing
// else (`GlassesWire.text`), and their font has no Devanagari, Arabic, Hebrew, Thai or Korean at all.
const drawable = (text) => !/[^\u0020-\u007e\u00a1-\u017f\u20ac\u2018-\u201e\u2010-\u2015\u2026]/.test(String(text ?? ""));

// A respelling made safe for the glasses: plain letters, hyphens and a little punctuation, nothing else.
function plainSay(text) {
  return String(text ?? "")
    .normalize("NFD").replace(/\p{M}+/gu, "")
    .replace(/[\u2018\u2019\u02BC]/g, "'").replace(/[\u2010-\u2015]/g, "-").replace(/ß/g, "ss")
    .replace(/[^A-Za-z' ,.?!-]+/g, " ")
    .replace(/\s+/g, " ").replace(/ ([,.?!])/g, "$1").replace(/-{2,}/g, "-").trim();
}

const HINDI = ["है", "हैं", "नहीं", "क्या", "और", "मैं", "हूँ", "हूं", "था", "थी", "थे", "कहाँ", "कहां", "मुझे", "यह", "वह", "में", "को"];
const MARATHI = ["आहे", "आहेत", "आहात", "आहेस", "नाही", "काय", "आणि", "मी", "मला", "होता", "होती", "होते", "कुठे", "तुम्ही", "आम्ही", "हे", "ते"];

// Whether a rendering asked for in Marathi came in Hindi, or the other way round: by the small words only one
// of them has (and the letter ळ, which Hindi does not use). False for the other languages and when unsure.
function wrongTongue(text, language) {
  if (language !== "hi" && language !== "mr") return false;
  const words = String(text ?? "").split(/[^\u0900-\u097F]+/u).filter(Boolean);
  const count = (list) => words.filter((word) => list.includes(word)).length;
  const hindi = count(HINDI);
  const marathi = count(MARATHI) + words.filter((word) => word.includes("ळ")).length;
  return language === "mr" ? hindi > marathi : marathi > hindi;
}

// What Claude answered, as { spoken, translation, phrases }: `spoken` is `language`, "en" or "none", and
// `phrases` is [{ text, say, means }] only for a line that was English and only when every phrase has all
// three; otherwise it is empty and the translation stands alone. Null when the answer is not that JSON at all.
// With `language` null any language may have been spoken: `spoken` is then whatever two or three letters came,
// and `language` its name as given.
function sayParsed(reply, language) {
  const text = String(reply ?? "");
  const from = text.indexOf("{");
  const to = text.lastIndexOf("}");
  if (from < 0 || to < from) return null;
  let made;
  try {
    made = JSON.parse(text.slice(from, to + 1));
  } catch {
    return null;
  }
  if (!made || typeof made !== "object" || Array.isArray(made)) return null;
  const one = (value) => (typeof value === "string" ? value.replace(/\s+/g, " ").trim() : "");
  const code = typeof made.spoken === "string" ? made.spoken.trim().toLowerCase() : "";
  const spoken = (language ? [language, "en", "none"].includes(code) : /^[a-z]{2,4}$/.test(code)) ? code : "";
  const translation = one(made.translation) || one(made.translated);
  if (spoken === "none" || /^NONE\.?$/i.test(translation)) return { spoken: "none", translation: "", phrases: [] };
  if (!spoken || !translation) return null;
  let phrases = [];
  if (spoken === "en") {
    // The whole sentence respelled in one go is taken as one phrase.
    const given = Array.isArray(made.phrases) && made.phrases.length
      ? made.phrases
      : [{ text: translation, say: made.say_it ?? made.say, means: made.means }];
    phrases = given.map((phrase) => ({ text: one(phrase?.text), say: plainSay(phrase?.say ?? phrase?.say_it), means: one(phrase?.means) }));
    // Letters to say, for every phrase, or none of it is trusted.
    if (phrases.some((phrase) => !phrase.text || !/[A-Za-z]{2}/.test(phrase.say))) phrases = [];
  }
  return { spoken, translation, phrases, ...(language ? {} : { language: one(made.language) }) };
}

// How much the Translate page of the glasses shows: five lines of about 38 letters, the first part bright and
// the second dim under it. Two lines for what is written and three for how it is said, which runs longer.
const LENS = { written: 76, say: 114, mark: "say: " };

// A phrase too long for the lens, cut between words into pieces that fit: the same cut in what is written and
// in how it is said when they have a word each for each other, and by its meaning's share otherwise.
function pieces(phrase, fits) {
  if (fits([phrase])) return [phrase];
  const [text, say, means] = [phrase.text, phrase.say, phrase.means].map((part) => part.split(" ").filter(Boolean));
  if (say.length < 2) return [phrase];
  const half = Math.ceil(say.length / 2);
  const share = (words) => (words.length === say.length ? half : Math.ceil(words.length / 2));
  const halves = [
    { text: text.slice(0, share(text)).join(" "), say: say.slice(0, half).join(" "), means: means.slice(0, share(means)).join(" ") },
    { text: text.slice(share(text)).join(" "), say: say.slice(half).join(" "), means: means.slice(share(means)).join(" ") },
  ];
  return halves.flatMap((one) => pieces(one, fits));
}

// The phrases as what the glasses show, one screen after another: [{ top, under }], `top` bright and `under`
// dim. A language the glasses can draw is the words with "say: ..." under them; one they cannot is "say: ..."
// with what it means under it. Each screen holds as many whole phrases as fit, so a long sentence is read a
// part at a time and never cut short.
// Whether they can draw it is known for the four languages with rules of their own and otherwise seen from the
// words. With `say` false a language they can draw is shown as written only; one they cannot is still said.
function sayCards(phrases, language, limits = LENS, { say: wanted = true } = {}) {
  const drawn = SAID[language]?.drawn ?? phrases.every((phrase) => drawable(phrase.text));
  const join = (parts) => parts.filter(Boolean).join(" ");
  const card = (group) => {
    const say = !wanted && drawn ? "" : limits.mark + join(group.map((phrase) => phrase.say));
    return drawn
      ? { top: join(group.map((phrase) => phrase.text)), under: say }
      : { top: say, under: join(group.map((phrase) => phrase.means)) };
  };
  const fits = (group) => {
    const made = card(group);
    return bytes(drawn ? made.top : made.under) <= limits.written && bytes(drawn ? made.under : made.top) <= limits.say;
  };
  const cards = [];
  let group = [];
  for (const phrase of phrases.flatMap((one) => pieces(one, fits))) {
    if (group.length && !fits([...group, phrase])) {
      cards.push(card(group));
      group = [];
    }
    group.push(phrase);
  }
  if (group.length) cards.push(card(group));
  return cards;
}

// --- what is here ---------------------------------------------------------------------------------------------

const rules = {
  load, prompt, tools, bytes,
  DEFAULT_PHRASE, syllables, checkPhrase, soundOf, apart, onlyCalled, wake, firstPhrase,
  CARD_MAX, cardKind, fitCard, isNone, lookupIn, cardMaterial,
  TIMER_MAX, lengthSaid, timerSaid, timerDetto, viaggioDetto,
  ANSWER_MAX, shortWhen, dueSaid, nowWords, isCapture, withoutAsides, fitAnswer, stamp,
  sortedAs, todoOf, todoSaid, reminderIn, localStamp, reminderMaterial, whereSaid,
  OWN, ownVerdict,
  SAID, TONGUES, TONGUE_KEPT, LENS, pairOf, toldTongue, seenTongue, enoughSaid, learnTongue, wrongTongue,
  sayRules, autoRules, translateRules, translateRest, translateMaterial, drawable, plainSay, sayParsed, sayCards,
};

// For Swift: `name` and its arguments as a JSON list in, { value, state } as JSON out. `state` is the first
// argument as the rule left it, for `learnTongue`, which changes what it is given. With no arguments a constant
// such as "LENS" is given back. A rule that fails throws.
function call(name, args) {
  if (!Object.keys(rules).includes(name)) throw new Error(`There is no rule "${name}".`);
  if (typeof rules[name] !== "function") return JSON.stringify({ value: rules[name] });
  const given = JSON.parse(args);
  const value = rules[name](...given);
  return JSON.stringify(name === "learnTongue" ? { value, state: given[0] } : { value });
}

return { ...rules, call };
})();
