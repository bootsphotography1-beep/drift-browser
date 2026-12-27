/* The light on the landscape right now. The host knows what every minute of the
   day looks like (src/daylight.rs). This asks for the minute on the clock, and
   again as time goes by while somebody can see the country. */
const daylight = (() => {
  let now = null,
    shown = null, // a minute to look at instead of the real one, for tests
    asked,
    arrive;
  const ready = new Promise((done) => (arrive = done));
  const minute = () => {
    const d = new Date();
    return shown ?? d.getHours() * 60 + d.getMinutes();
  };
  function ask() {
    const m = minute();
    if (m === asked) return;
    send({ daylight: (asked = m) });
  }
  window.receiveDaylight = (light) => {
    if (light.minute !== asked) return; // a later question is on its way
    now = light;
    arrive();
    sky.tint();
  };
  return {
    ready,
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
