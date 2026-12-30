// Loaded in front of the relay in some tests: the clock stands still, so what is sent to a model is the same
// each time. Timers still run.
const Real = Date;
const at = Real.parse(process.env.FROZEN_AT);
globalThis.Date = class Date extends Real {
  constructor(...given) {
    if (given.length) super(...given);
    else super(at);
  }
  static now() { return at; }
};
