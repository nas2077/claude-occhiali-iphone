"use strict";
// Written by hand in the shape RayNeo's build tool gives an app (one bundle, everything taken
// from `globalThis.rapp`, `main` called at the end), to show that such a file runs unchanged when
// it keeps to the parts of `rapp` that Lens has.
var __rpkEntry = (() => {
  var r = globalThis.rapp, Column = r.Column, KeyEvent = r.KeyEvent, Space = r.Space, Text = r.Text, UIScene = r.UIScene,
    state = r.state, timers = r.timers, storage = r.storage, appContext = r.appContext, ui = r.withUIConfigure;
  class CounterScene extends UIScene {
    count = 0;
    kept = 0;
    seconds = 0;
    width = state(540);
    title = state("COUNTER");
    main = state("0");
    detail = state("Turn to count, press for zero.");
    onCreate() {
      super.onCreate();
      storage.get("count").then((saved) => {
        if (typeof saved !== "number" || this.count !== 0) return;
        this.count = this.kept = saved;
        this.main.set(String(saved));
      }).catch(() => {});
      timers.setInterval(() => { this.seconds += 1; this.title.set("COUNTER  " + this.seconds + " s"); this.keep(); }, 1000);
    }
    // Kept for the next run. Not at every step of the crown: Lens allows 60 changes a minute.
    keep() {
      if (this.seconds % 2 !== 0 || this.count === this.kept) return;
      this.kept = this.count;
      storage.set("count", this.count).catch(() => {});
    }
    onResize(size) { super.onResize(size); this.width.set(size.width - 24); }
    onInputEvent(event) {
      if (!(event instanceof KeyEvent) || event.repeat) return;
      if (event.key === "ArrowRight" || event.code === 22) this.count += 1;
      else if (event.key === "ArrowLeft" || event.code === 21) this.count -= 1;
      else if (event.key === "Enter") this.count = 0;
      this.main.set(String(this.count));
    }
    buildContent() {
      return ui(Column, [{ justify: "start" }, () => {
        ui(Text, [{ str: this.title, maxLines: 1 }], (e) => e.style({ width: this.width, height: 24, fontSize: 14, textColor: 0x9de9c6 }));
        Space(6);
        ui(Text, [{ str: this.main, maxLines: 4 }], (e) => e.style({ width: this.width, height: 116, fontSize: 24, textColor: 0xf4fff9 }));
        Space(6);
        ui(Text, [{ str: this.detail, maxLines: 2 }], (e) => e.style({ width: this.width, height: 44, fontSize: 14, textColor: 0x8fb8a6 }));
      }], (e) => e.style({ width: 540, height: 220, padding: 12, background: 0 }));
    }
  }
  return { main: () => appContext.runScene(CounterScene) };
})();
(function () {
  const main = __rpkEntry.main;
  const report = (error) => { try { globalThis.rapp?.reportCrash?.(error, "main"); } catch (_) {} };
  try {
    const result = main(globalThis.__appRuntimeMeta.argv.slice());
    if (result && typeof result.then === "function") result.catch((error) => { report(error); throw error; });
  } catch (error) { report(error); throw error; }
})();
