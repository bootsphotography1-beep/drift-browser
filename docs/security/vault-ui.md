# The vault's chrome

How the sealed chrome and the host talk about the vault of
[vault-api.md](vault-api.md). The host is `src/desktop/locker/`, the chrome is
`src/desktop/vault/`. Nothing here is reachable from a page.

## What the chrome may know

| Data | Where it may be | For how long |
| --- | --- | --- |
| Site, username, card brand and last four digits | State of the surface that shows it | Until it is dismissed or locks |
| A saved password or card number | One `vaultSecret` call into text nodes of the open detail panel, after a check | 30 seconds at most |
| A value somebody types into an editor | That input, then one command | Until it is sent or the editor closes |
| The password a page just submitted | Never. A fixed mask of eight dots stands for it | |
| A card's security code | The one input that asks for it, then one command. Never stored | Until it is sent |

A copied secret goes from the vault to the clipboard inside the host. It is kept
out of the clipboard's history and away from nearby devices. floe takes it back
after 60 seconds, or when the computer locks or sleeps, unless something else has
been copied since. Any app can read it until then. Nothing of the above is written to a log, an attribute, a class or an HTML string.
Every command needs a trusted press or key.

## Floating view: `state.vault`

One at a time, and never together with the command view or a menu. The host
renders it with `window.render(state)` and moves it on with
`window.vaultUpdate(token, changes)`, which merges `changes` into the same
object. A token that is not the one on screen is ignored.

A page decides when a view comes up and so what is under the pointer then. No
button in one counts until it has been there for half a second, and the press has
to begin after that. The same goes for each new step and for a row that asks again.

The prompt after a sign-in (`prompt.js`):

    {kind: "prompt", token, site, mode: "login" | "save" | "update", user, lookalike,
     phase: "ask" | "checking" | "ready" | "saving" | "saved" | "same" | "failed",
     replaces: null | username, peek: false, tip: x, error: null | code}

- `ask`: nothing has been compared yet. The press is `{review: token}`, which
  checks the device. The core cannot say before that if a login exists.
- `ready`: `mode` is now certain. `replaces` names the login that an update
  overwrites. The press is `{accept: token}`, with a check of its own.
- `failed`: the check used the submitted password up, so there is no second try.
  It says so, with one button to close it.
- `same`: it is already saved. It says so and leaves.
- `tip` is where the key in the address field stands, in the view's own pixels.
- `peek` is whether the host can show the submitted password. See the limits.
- Others: `{later: token}`, `{never: token}`, `{cancel: token}` while checking.
- Before it opens, the host calls `window.vaultKey(token)` in the chrome window.
  The address field shows its key and answers once with
  `{spot: [token, [x, y, width, height, keyX]]}`, which is where the view goes.
  `window.vaultKey(null)` takes the key away.
- The prompt never takes the keyboard from the page. A press on the key in the
  address field sends `{focus: token}`, and the host then moves the keyboard in
  and calls `window.vaultFocus()`.
- Its glass shows what is behind it. See [the glass](#the-glass).
- `{height: [token, px]}` reports the room that the slab needs, with 8px above it
  and 24px under it for its shade.
- `window.vaultPeek(token, value)` is ready for a host that can show the submitted
  password. Nothing calls it yet, and without `peek` there is no button for it.

### The glass

One clear, neutral glass (`glass` in `shared.js`) lies under the prompt, the menu, the
locked tile and the list. None of them takes a color from the chosen ink.

- On macOS the system blurs what is behind the prompt and the menu, and floe sees
  none of it. On Windows every view is a window of its own, so the host sends
  pictures of the views that these two cover, chrome first:
  `window.vaultBehind(token, index, of, [x, y, width, height], jpeg)`. They go to
  this one view of floe's own and nowhere else: not to a page, a file or a log.
  They are blurred there and dropped when it closes. None are taken when the glass
  is off in Settings.
- For a menu that opens upwards, `y` counts from its lower edge, because its top
  moves while it grows.
- The pictures are drawn at a quarter of their size, which a blur of 14px hides.
- The locked tile and the list lie in the chrome window itself. There the web engine
  blurs what is behind them, on macOS too, and no picture is taken.
- All four have the same fill (`--smoke`), blur, rim and dots. The fill is just dense
  enough to read white words over a white page, so no text needs a band of its own.
- What stands on the glass has one tone at most (`--wash`), which lifts it a little
  and is at rest never laid on itself. What is chosen also has a thin white outline.
- On macOS the fill is thinner on all four, because less light reaches it: through the
  system's own glass under the floating views, and through Settings, which are
  see-through themselves. That brings both systems to about the same tone.
- The clarity slider can make the glass denser and never thinner than this.
- With less transparency, more contrast or forced colors, or with the glass off in
  Settings, all four are solid `#131314` without a blur.

`tests/vault_glass_ui.py` measures the contrast of every text, pixel by pixel, over
white, black, striped and colored pages.

The menu under a field (`menu.js`):

    {kind: "menu", token, for: "login" | "card", site, up: false,
     phase: "locked" | "checking" | "open" | "code" | "filling" | "failed",
     lookalike, filter: "", keys: false, error: null | code,
     rows: [{index, site, name, eligible, user} | {index, site, name, eligible, brand, last4}]}

- `locked` shows the single row "Unlock to fill". It appears for every eligible
  field, because the core reveals nothing about matches before the check.
  The press is `{suggest: token}`.
- `rows` are for this exact origin. `filter` is what the field holds, sent on
  while somebody types in the page. `keys: true` means that they pressed the
  down arrow there and the view now has the keyboard.
- `{fill: [token, index]}` asks for a login. A card first shows the `code`
  step in the same place, then sends `{fillCard: [token, index, code]}`.
- `{height: [token, px]}` reports the height that the slab needs.
- `{cancel: token}` while checking, `{later: token}` to close it.

## The chrome window: Passwords & Cards

    window.vaultScreen({phase: "none" | "locked" | "checking" | "open" | "failed", token,
      error, rows: [{index, site, name, user, eligible} | {index, site, name, brand, last4, eligible}]})
    window.vaultSecret(token, index, {user, password} | {name, number, month, year})
    window.vaultDone(token, "copied" | "saved" | "deleted" | "failed" | "canceled", error)

Commands: `"open"` (the page is on screen and wants its phase), `"create"`,
`"unlock"`, `"lock"`, `"stop"` (cancel the check that is on screen),
`{stay: token}`, `{reveal: [token, index]}`, `{copy: [token, index, field]}`
with `password`, `user`, `number` or `holder`, `{delete: [token, index]}`,
`{addLogin: [token, site, user, password]}`,
`{addCard: [token, site, name, number, month, year]}`,
`{editLogin: [token, index, user, password]}`,
`{editCard: [token, index, name, number, month, year]}`.

An edit replaces the whole entry, because the vault never hands a stored value
to an editor. After every change the host sends `vaultScreen` again with a new
token, and then `vaultDone` with that one. A revealed value is only shown while the
window has the keyboard. `stay` says that somebody is still using the list, at most every ten
seconds. Thirty seconds without it lock the list, and five minutes always do.

Errors are one of `denied`, `unavailable`, `invalid`, `unsafe`, `stale`,
`conflict`, `corrupt`, `full` and `storage`, all from the core. The host adds
`clipboard`, if the system did not take a copy, and `legacy`, if a login is added
for a site whose logins are in the older store. No other detail reaches the chrome.

## The host

- It only acts where a vault exists, and somebody makes one in Settings. Until
  then every site works with the older store as before. A site has one place for
  its logins: one that has some in the older store goes on with that.
- The page is told nothing about what is saved, and what detect.js reports about a
  form can only make the core refuse. The page never supplies the address that
  counts. It can forge every report, so none of them does more than bring up or
  close a view of its own tab.
- The keyboard only moves into the menu when the engine itself has just seen the
  down arrow go to a page. After somebody closes a menu, its tab cannot bring up
  another one for two seconds.
- An answer is dropped if the tab, the space or the container is not the one that
  asked any more.
- A submitted password is held in the core and wiped there. The question comes
  only after the engine has seen the sign-in succeed: a 2xx answer, no password
  field on the page, and a changed session cookie that scripts cannot read, or for
  a changed password the words that say so. The cookies are compared through a
  keyed digest that dies with the process.
- Right before a fill the engine is asked about the form again. The core compares
  it with the one that was chosen for, and the page's own script once more before
  each value. Dismissing the menu before that point stops the fill.
- Leaving the page closes the menu. Locking the screen, sleep and deleting a
  container lock every vault and drop whatever was waiting.

## Limits

- macOS only keeps the vault's key for an app with an application identifier, which
  takes a provisioning profile. Any other build, also one that is signed without a
  profile, asks for Touch ID and then says that the vault cannot be opened.
- The core has no way to show a submitted password again, so `peek` is false.
- Review and accept are two checks, and so are the look at the matches and the
  fill itself. The core ties one check to one act.
- It cannot be known before a check whether a login exists. So "Unlock to fill"
  shows on every sign-in form, until a look has found nothing for that site, and
  a login that was typed by hand is asked about even if it is saved.
- A sign-in that ends on another host, that sets no such cookie, or that never
  leaves its page on macOS brings no question.
- A page can guess some things from the outside. It can tell that a menu lies over
  it, from the pointer that leaves or the focus that goes after a real press of the
  down arrow. A menu that no longer comes up means that a look found nothing. It
  can also see that floe looks for a password field after a sign-in, because that
  script shares its world. It learns no name, no number and no secret.
- A secret copied within the last 60 seconds stays on the clipboard if floe quits.
- Card fields inside a frame of a payment provider are not filled.
- Cards have no name of their own in the core. They show the brand and four digits.
- Values that are revealed or typed in Settings pass through the chrome process.
  Its strings cannot be wiped, only dropped.
- A deleted container leaves its key in the system's store. It opens nothing.
