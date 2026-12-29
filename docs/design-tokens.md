# Design tokens and general property transitions

`src/design_tokens.rs` defines reusable named tokens and interpolatable
property values. The renderer wires both into live paint.

## Theme resolution and precedence

Hosts can supply a shared `Rc<RefCell<TokenSet>>` through
`App::design_token_set()`. The native window passes that handle into
`WidgetRenderer::set_design_tokens()` once per frame. At the start of every
live draw the renderer resolves the token set onto `App::theme()` and paints
with the resulting `Theme`.

Resolution precedence, from lowest to highest:

1. The base `Theme` field passed to `WidgetRenderer::draw*` (including any
   explicit `App::theme()` override).
2. Tokens inherited from parent `TokenSet`s, following aliases.
3. Locally declared tokens in the active `TokenSet` (a local token shadows an
   inherited one).

Token names are the snake_case `Theme` field names (`surface`, `surface_border`,
`accent`, `panel_radius`, `body_font_size`, and so on). A field only changes
when the token resolves to the matching kind: color token names only take
`Color` tokens, numeric token names only take `Number` tokens. A missing token
or a wrong-kind token leaves the base `Theme` value untouched, so an app theme
override wins for every field the token set does not bind. Bound tokens win
over the base field value.

The resolved `Theme` participates in the renderer's normal cache keys, so
mutating a shared token set in place changes the effective theme and
invalidates the cached scene and node scene entries for affected widgets on the
next frame.

## General property transitions

`TransitionProperty` names the supported non-opacity paint channels:

| Property | Value kind | Paint integration |
| --- | --- | --- |
| `FillColor` | `Color` | card and button fills |
| `BorderColor` | `Color` | card border |
| `BorderWidth` | `Number` | card border width |
| `Radius` | `Radius` | card and button corner radius |
| `PositionX`, `PositionY` | `Number` | stack/flow subtree paint offset |
| `Width`, `Height` | `Number` | numeric channels available to paint paths |
| `Opacity` | `Number` | compatibility channel beside the existing opacity path |

Interpolation rules:

- Colors interpolate component-wise in straight sRGBA; component endpoints are
  exact and interior samples are finite-safe.
- Numbers interpolate linearly with finite-safe endpoints.
- Radius interpolates each corner independently.
- Endpoints are exact even across mismatched kinds; an interior cross-kind
  sample fails closed to the start value.
- Zero duration jumps directly to the destination.
- Progress is shaped by the shared `transition::Ease` curves over the
  transition's own duration.

`PropertyTransitionState` adds an explicit millisecond clock and current
sample. Retargeting uses the value sampled at the current clock as the next
leg's start, so interrupted and reversed transitions are continuous instead of
jumping. `WidgetRenderer::transition_property` stores these per
`(NodePath, TransitionProperty)` and samples them from the renderer animation
clock. Active transitions keep `has_active_animations()` true and bypass cached
scenes for the animated subtree, so each frame repaints with the current
interpolated value.
