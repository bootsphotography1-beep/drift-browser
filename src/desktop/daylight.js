/* The light on the landscape right now. The host knows what every minute of the
   day looks like in every place (src/daylight.rs). This asks for the minute on
   the clock, and again as time goes by while somebody can see the country. */
const daylight = (() => {
  let now = null,
    shown = null, // a minute to look at instead of the real one, for tests
    asked = [],
    waiting = [];
  const minute = () => {
    const d = new Date();
    return shown ?? d.getHours() * 60 + d.getMinutes();
  };
  function ask() {
    const next = [minute(), placeNow()];
    if (next.every((v, i) => v === asked[i])) return;
    send({ daylight: (asked = next) });
  }
  window.receiveDaylight = (light) => {
    // A later question is on its way.
    if (light.minute !== asked[0] || light.scene !== asked[1]) return;
    now = light;
    for (const done of waiting.splice(0)) done();
    sky.tint();
  };
  return {
    // Asks, and waits until there is light on the place that is shown now.
    ready() {
      ask();
      return now?.scene === asked[1] ? Promise.resolve() : new Promise((done) => waiting.push(done));
    },
    ask,
    get now() {
      return now;
    },
    // `null` goes back to the clock on the wall.
    preview(m) {
      shown = m;
      ask();
    },
  };
})();
