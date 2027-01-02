# Interactive 3D views

Drag the plate to turn it. Change the number to resize all the openings. Choose **Ring** to select the eight faces around one opening, or select a single face or edge from **Objects**.

```demo
route: scene3d
title: Perforated plate
size: l
caption: Turn the plate or edit its radius. Fit brings the entire plate back into view.
```

## Scene3d

Give each mesh a stable key. Supply one normal for each vertex and one object ID for each triangle. Repeat an ID to treat several triangles as one face. Supply actual edges separately so the view can leave the triangulation invisible.

```rust
use rusty_gui::prelude::*;

let mut view = Scene3d::new("Ramp");
let a = [0., 0., 0.];
let b = [3., 0., 0.];
let c = [0., 2., 1.];
let mesh = Mesh3d::new(
    vec![a, b, c],
    vec![[0., -1., 2.]; 3],
    vec![[0, 1, 2]],
    vec![42],
    vec![Line3d::new(1, a, b), Line3d::new(2, b, c), Line3d::new(3, c, a)],
)?;
view.set_mesh(7, mesh);
view.set_color(7, Some(Theme::default_light().palette.success));
view.set_grid(true);
view.set_view(View3d::Isometric);
# Ok::<(), SceneError>(())
```

Prepare large meshes on a worker. Check input sizes before allocating the source arrays. Construction checks lengths, index ranges, coordinates, normal directions and a preparation budget. The default allows one million triangles and segments combined and three million vertices. Use `Mesh3d::with_budget` to choose the count for the device.

The first installation also places an identity instance under the same key if free. Use `set_instance` with a new instance key, a mesh key and a `Transform3d` for another copy. Replacing the definition updates every copy and preserves the camera. Remove just one placement with `remove_instance`. Removing the mesh also removes all its placements.

## Placement colors

Call `set_color(placement, Some(color))` after placing the mesh. The color follows that placement when it moves or the mesh changes. It affects the shaded surface only. The renderer ignores alpha and keeps the theme for selection, hover, edges, section hatching and change previews. Pass `None` to restore the theme. Removing a placement forgets its color. An unknown key does nothing.

Try `cargo run --example scene3d -- --color`. Software, desktop GL and WebGL use the same colors. Ship `web/scene3d.mjs` with the matching Wasm module. Each placement now carries three more values for red, green and blue before its selection list. The web renderer reuses buffers when turning the view. It checks for graphics errors once on frames that allocate storage or resize the drawing buffer, so ordinary turns need no such wait.

## Navigation

The camera is orthographic. Z points up. A drag orbits around the hit, or around the camera target on empty space. Shift-drag pans. The wheel zooms around the pointer. Two fingers can slide, pinch and turn together. One finger orbits, and a second one that comes later takes over without choosing anything. A pinch on a touchpad zooms the view too. In a browser the page around keeps its size while the fingers are on the view.

| Key | Result |
| --- | --- |
| Arrows | Orbit |
| Shift and arrows | Pan |
| Plus or minus | Zoom |
| Home or F | Fit all |
| 1 through 7 | Front, back, left, right, top, bottom, isometric |
| Page Up or Page Down | Select the previous or next object |
| Escape | Clear selection or cancel a drag |
| Tab | Visit anchored controls and leave the view |

Use `transition` for a short turn or `face_view` to center a surface hit. Both honor reduced motion. Save `camera()` and restore with `set_camera`. After changing a view from outside its own event handler, request layout and repaint as for other controls.

## Picking and anchors

`pick(pixel, touch)` returns one candidate per object. Visible endpoints and segments have priority within six logical pixels for a mouse or pen and twelve for touch. Obscured candidates follow in depth order. Depth is signed distance behind the camera target plane. Smaller values are nearer. The normal is zero on lines and points. A snapped endpoint keeps the owning edge ID. Use a zero-length segment for an independent point. Turn off `Line3d::snap` at interior samples of curves.

Alt-drag left to right to contain entire objects, or right to left to cross them. Both select through the scene. Use `region` for the same queries from your own tools. The example pairs `objects` with a keyboard-accessible list and calls `select` with the same IDs used for pointer hits.

Give each face a stable ID and use it for every triangle of that face.
Keep a map in the app from each face ID to its group, such as a hole.
Keep the list of face IDs for each group too.
When `pick` returns a `Kind3d::Face` hit, look up the group using `hit.target.id`.
Pass all its face targets to `select`, keeping `hit.target.instance` so other copies stay unselected.

After layout, `project` gives window coordinates and visibility. Pass a shared widget to `anchor` with a world position, a logical offset and a screen size. The view moves its leader and child together, clips to the viewport and hides the child behind opaque surfaces. Use `move_anchor` when a model changes. See the number field in the example.

## Drawing and recovery

Browser builds use WebGL 2 through the portable host. Ship the matching host scripts, including `scene3d.mjs`. A custom Wasm host can provide `env.rg_scene3d` returning zero to choose software drawing. The scene retains its geometry across context loss. The depth-buffered software path also supplies headless pictures. `set_draw_budget` controls attachment area and the software work guard for unusually dense geometry. The view redraws after a change and stops requesting ticks when motion finishes.

Run `cargo run --example scene3d` for the standalone example. Add `-- --large` to inspect the generated plate with 12,806 faces and 211,212 triangles.

## Cutting a solid

Pass `Some(Plane3d::new(point, normal)?)` to `set_cut`. The normal points toward the discarded half. Call `set_cut(None)` to restore the complete model. A section retains the camera and clips the actual geometry, including explicit edges. Window and crossing queries, keyboard traversal and anchors use the section too. The cap is a separate `Kind3d::Cap` target with ID zero per placement. Match this additional variant when handling hits.

Supply closed shells for solid sections. The fill alternates across contours, so a bore stays empty and an island in a bore stays solid. Open triangle soups have no defined interior. Section preparation happens when the plane or placements change. The default limit is two million output primitives per placement and four times that many active sweep crossings. Choose a budget with `set_section_budget`. A rejected plane keeps the old section. If a replacement mesh exceeds the budget, check `section_error()` and rebuild or clear the cut.

Use `--section` on the standalone example or the `section` route of the browser example to inspect a section through the openings.

## Previewing changes

Use `set_material(instance, Material3d::Added)` for a translucent addition with plus signs. `Material3d::Removed` adds minus signs and diagonal hatching. Restore `Material3d::Solid` to return to opaque drawing. The material belongs to the placement, so the same geometry can show the original and a preview. Transparent faces remain candidates and allow picks and anchors on surfaces behind them. An opaque face still occludes them.

Previews draw from far to near by placement center. Each contributes its front surface once. Split interpenetrating changes into separate, nonintersecting volumes if their exact blend order matters. Call `set_edges(true, true)` to include hidden edges as dashes. The example accepts `--changes` or the browser route `changes`.

## Move and turn handles

`handle(label, point, axis, kind, step)` installs a grip with a fixed logical size. Choose `Handle3d::Move` for a world-axis displacement or `Handle3d::Turn` for a right-handed angle in radians. A move projects onto the visible axis. When looking along that axis, drag up to move in the positive direction. Turn by dragging the grip around its center.

Drain `take_handle_event()` in a loop after input and apply the total delta or angle to the model at the start of the gesture. `Changing` previews it, `Finished` accepts it, and `Cancelled` restores the starting model. Use `move_handle` to set the new origin on acceptance. Tab visits the grips. Arrows preview one step, Enter accepts, and Escape or lost focus rolls back. Accessibility increment and decrement actions apply one step directly. The example demonstrates these transactions with `--handles` or the browser route `handles`.

## Native rendering

On macOS a Metal window uses a depth attachment and retains the vertex buffers for each mesh. The window compositor samples the finished color texture directly. A screenshot or an explicit call to `ImageData::rgba()` obtains CPU pixels on demand.

After layout, `render_offscreen(theme, scale)` returns the actual `Backend3d` and an image, with automatic software fallback. Use `render_software(theme, scale)` for a CPU reference. Both return `None` for an empty viewport, invalid scale or failed preparation. Headless widget snapshots continue to use the CPU.

Linux and Windows use desktop OpenGL 3.3 with a private EGL or WGL context. An updated view transfers its color image once for X11 or GDI composition. Moving a menu over an unchanged view reuses that image. Missing hardware and device failures use software. `Backend3d::OpenGl` identifies the desktop GL result.
