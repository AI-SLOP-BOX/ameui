#ifndef AME_UI_H
#define AME_UI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct AmeRuntime AmeRuntime;

/* Incremented on breaking ABI or ownership changes. Current version: 2. */
uint32_t ame_ui_abi_version(void);
/* Ame source theme: 0 = light, 1 = dark, -1 for an invalid handle. */
int32_t ame_runtime_theme(const AmeRuntime *runtime);
/* Override the runtime theme: 0 = light, 1 = dark. Returns 1 on success;
 * error_out receives an owned diagnostic on failure when non-NULL. */
int32_t ame_runtime_set_theme(AmeRuntime *runtime, int32_t theme, char **error_out);
/* Runtime calls are mutex-serialized. Do not race ame_runtime_free with calls.
 * Error slots must start as NULL or contain an Ame-owned string; Ame frees a
 * prior Ame-owned string when reusing the slot. Other returned strings remain
 * caller-owned and must be freed with ame_string_free; set an error slot to
 * NULL after freeing its current value. */
/* Compile NUL-terminated UTF-8 source. On failure, *error_out is an owned message. */
AmeRuntime *ame_runtime_new(const char *source, char **error_out);
/* Language edition identifiers for ame_runtime_new_with_edition. */
#define AME_EDITION_LEGACY 0u
#define AME_EDITION_2026 2026u
/* Compile using an explicit language edition; invalid identifiers return NULL. */
AmeRuntime *ame_runtime_new_with_edition(const char *source, uint32_t edition, char **error_out);
/* Dispatch a declared action. Host actions are queued for ame_runtime_next_action.
 * Returns 1 on success, 0 on failure; error_out receives an owned diagnostic. */
int32_t ame_runtime_invoke(AmeRuntime *runtime, const char *action, char **error_out);
/* Emit typed control events from a foreign frontend. Actions must be declared
 * in the Ame source. Text values are UTF-8, checked must be 0 or 1. */
int32_t ame_runtime_emit_text_change(AmeRuntime *runtime, const char *action, const char *value, char **error_out);
int32_t ame_runtime_emit_string_action(AmeRuntime *runtime, const char *action, const char *value, char **error_out);
int32_t ame_runtime_emit_checkbox_change(AmeRuntime *runtime, const char *action, int32_t checked, char **error_out);
int32_t ame_runtime_emit_number_change(AmeRuntime *runtime, const char *action, double value, char **error_out);
/* Poll a queued action declared as `action name;`. Returns an owned name or NULL. */
char *ame_runtime_next_action(AmeRuntime *runtime);
/* Poll a typed host event as owned JSON, e.g.
 * {"name":"query_changed","value":"hello","binding":null,"target":null}.
 * Direct `bind:` controls set `binding` to the host-owned binding name.
 * Returns NULL when no event is queued. Free the result with ame_string_free. */
char *ame_runtime_next_event_json(AmeRuntime *runtime);
/* Current versioned ViewTree JSON, or NULL on error. */
char *ame_runtime_view_json(AmeRuntime *runtime);
char *ame_runtime_view_json_with_error(AmeRuntime *runtime, char **error_out);
char *ame_runtime_app_name(const AmeRuntime *runtime);
/* Typed state getters return 1 on success, 0 for missing/wrong type, -1 for invalid arguments. */
int32_t ame_runtime_get_int(const AmeRuntime *runtime, const char *name, int64_t *output);
int32_t ame_runtime_get_float(const AmeRuntime *runtime, const char *name, double *output);
int32_t ame_runtime_get_bool(const AmeRuntime *runtime, const char *name, int32_t *output);
/* Returned string is owned and must be freed with ame_string_free. */
char *ame_runtime_get_string(const AmeRuntime *runtime, const char *name);
/* Set host-owned bindings. Float accepts finite values; each returns 1 on success. */
int32_t ame_runtime_set_int(AmeRuntime *runtime, const char *name, int64_t value, char **error_out);
int32_t ame_runtime_set_float(AmeRuntime *runtime, const char *name, double value, char **error_out);
int32_t ame_runtime_set_bool(AmeRuntime *runtime, const char *name, int32_t value, char **error_out);
int32_t ame_runtime_set_string(AmeRuntime *runtime, const char *name, const char *value, char **error_out);
/* Set a typed scalar, optional scalar (including null), list, or record binding from JSON. */
int32_t ame_runtime_set_binding_json(AmeRuntime *runtime, const char *name, const char *json, char **error_out);
/* Serialized window configuration, returned as an owned JSON string. */
char *ame_runtime_window_json(const AmeRuntime *runtime);
void ame_runtime_free(AmeRuntime *runtime);
void ame_string_free(char *value);

/* Opaque CPU RGBA8 canvas for zero-JSON foreign language rendering. */
typedef struct AmeCanvas AmeCanvas;

#define AME_DRAW_RECT 1u
#define AME_DRAW_ROUNDED_RECT 2u
#define AME_DRAW_LINE 3u
#define AME_DRAW_CIRCLE 4u
#define AME_DRAW_CLIP_PUSH 5u
#define AME_DRAW_CLIP_POP 6u
#define AME_DRAW_RECT_OUTLINE 7u
#define AME_DRAW_CIRCLE_OUTLINE 8u
#define AME_DRAW_ROUNDED_RECT_OUTLINE 9u
#define AME_DRAW_ELLIPSE 10u
#define AME_DRAW_ELLIPSE_OUTLINE 11u
#define AME_DRAW_TRIANGLE 12u
#define AME_DRAW_TRIANGLE_OUTLINE 13u
#define AME_DRAW_ARC 14u
#define AME_DRAW_PIE 15u
#define AME_DRAW_QUAD_BEZIER 16u
#define AME_DRAW_PIE_OUTLINE 17u
#define AME_DRAW_RING 18u
#define AME_DRAW_RING_OUTLINE 19u
#define AME_DRAW_CAPSULE 20u
#define AME_DRAW_CAPSULE_OUTLINE 21u
#define AME_DRAW_CROSS 22u
#define AME_DRAW_DIAMOND 23u
#define AME_DRAW_DIAMOND_OUTLINE 24u
#define AME_DRAW_X_CROSS 25u
#define AME_DRAW_CHECKMARK 26u
#define AME_DRAW_HEXAGON 27u
#define AME_DRAW_HEXAGON_OUTLINE 28u
#define AME_DRAW_STAR 29u
#define AME_DRAW_STAR_OUTLINE 30u
#define AME_DRAW_PENTAGON 31u
#define AME_DRAW_PENTAGON_OUTLINE 32u
#define AME_DRAW_OCTAGON 33u
#define AME_DRAW_OCTAGON_OUTLINE 34u
#define AME_DRAW_ARROW 35u
#define AME_DRAW_DASHED_LINE 36u
#define AME_DRAW_PARALLELOGRAM 37u
#define AME_DRAW_PARALLELOGRAM_OUTLINE 38u
#define AME_DRAW_TRAPEZOID 39u
#define AME_DRAW_TRAPEZOID_OUTLINE 40u
#define AME_DRAW_DOUBLE_ARROW 41u
#define AME_DRAW_DOTTED_LINE 42u
#define AME_DRAW_CHEVRON 43u
#define AME_DRAW_RIGHT_TRIANGLE 44u
#define AME_DRAW_RIGHT_TRIANGLE_OUTLINE 45u
#define AME_DRAW_CIRCLE_SEGMENT 46u
#define AME_DRAW_REGULAR_POLYGON 47u
#define AME_DRAW_REGULAR_POLYGON_OUTLINE 48u

/* Fixed-size 32-byte POD draw command. `color_rgba` is packed 0xRRGGBBAA.
 * `p` layout by kind:
 *   RECT:           [x, y, w, h, 0, 0]
 *   ROUNDED_RECT:   [x, y, w, h, radius, 0]
 *   LINE:           [x0, y0, x1, y1, thickness, 0]
 *   CIRCLE:         [cx, cy, radius, 0, 0, 0]
 *   CLIP_PUSH:      [x, y, w, h, 0, 0]
 *   CLIP_POP:       ignored
 *   RECT_OUTLINE:   [x, y, w, h, thickness, 0]
 *   CIRCLE_OUTLINE:       [cx, cy, radius, thickness, 0, 0]
 *   ROUNDED_RECT_OUTLINE: [x, y, w, h, radius, thickness]
 *   ELLIPSE:              [cx, cy, rx, ry, 0, 0]
 *   ELLIPSE_OUTLINE:      [cx, cy, rx, ry, thickness, 0]
 *   TRIANGLE:             [x0, y0, x1, y1, x2, y2]
 *   TRIANGLE_OUTLINE:     [x0, y0, x1, y1, x2, y2] (1px outline)
 *   ARC:                  [cx, cy, radius, start_angle_rad, end_angle_rad, thickness]
 *   PIE:                  [cx, cy, radius, start_angle_rad, end_angle_rad, 0]
 *   QUAD_BEZIER:          [x0, y0, cx, cy, x1, y1] (1px stroke)
 *   PIE_OUTLINE:          [cx, cy, radius, start_angle_rad, end_angle_rad, thickness]
 *   RING:                 [cx, cy, inner_radius, outer_radius, start_angle_rad, end_angle_rad]
 *   RING_OUTLINE:         [cx, cy, inner_radius, outer_radius, thickness, 0]
 *   CAPSULE:              [x0, y0, x1, y1, radius, 0]
 *   CAPSULE_OUTLINE:      [x0, y0, x1, y1, radius, thickness]
 *   CROSS:                [cx, cy, half_size, thickness, 0, 0]
 *   DIAMOND:              [cx, cy, half_w, half_h, 0, 0]
 *   DIAMOND_OUTLINE:      [cx, cy, half_w, half_h, thickness, 0]
 *   X_CROSS:              [cx, cy, half_size, thickness, 0, 0]
 *   CHECKMARK:            [cx, cy, size, thickness, 0, 0]
 *   HEXAGON:              [cx, cy, radius, rotation_rad, 0, 0]
 *   HEXAGON_OUTLINE:      [cx, cy, radius, rotation_rad, thickness, 0]
 *   STAR:                 [cx, cy, outer_radius, inner_radius, rotation_rad, 0]
 *   STAR_OUTLINE:         [cx, cy, outer_radius, inner_radius, rotation_rad, thickness]
 *   PENTAGON:             [cx, cy, radius, rotation_rad, 0, 0]
 *   PENTAGON_OUTLINE:     [cx, cy, radius, rotation_rad, thickness, 0]
 *   OCTAGON:              [cx, cy, radius, rotation_rad, 0, 0]
 *   OCTAGON_OUTLINE:      [cx, cy, radius, rotation_rad, thickness, 0]
 *   ARROW:                [x0, y0, x1, y1, head_size, thickness]
 *   DASHED_LINE:          [x0, y0, x1, y1, thickness, dash_len]
 *   PARALLELOGRAM:        [x, y, w, h, skew_x, 0]
 *   PARALLELOGRAM_OUTLINE:[x, y, w, h, skew_x, thickness]
 *   TRAPEZOID:            [cx, top_y, top_w, bottom_y, bottom_w, 0]
 *   TRAPEZOID_OUTLINE:    [cx, top_y, top_w, bottom_y, bottom_w, thickness]
 *   DOUBLE_ARROW:         [x0, y0, x1, y1, head_size, thickness]
 *   DOTTED_LINE:          [x0, y0, x1, y1, radius, spacing]
 *   CHEVRON:              [cx, cy, size, angle_rad, thickness, 0]
 *   RIGHT_TRIANGLE:       [x, y, w, h, 0, 0]
 *   RIGHT_TRIANGLE_OUTLINE:[x, y, w, h, thickness, 0]
 *   CIRCLE_SEGMENT:       [cx, cy, radius, start_angle_rad, end_angle_rad, 0]
 *   REGULAR_POLYGON:      [cx, cy, radius, sides, rotation_rad, 0]
 *   REGULAR_POLYGON_OUTLINE:[cx, cy, radius, sides, rotation_rad, thickness] */
typedef struct AmeDrawCmd {
    uint32_t kind;
    uint32_t color_rgba;
    float p[6];
} AmeDrawCmd;

AmeCanvas *ame_canvas_new(uint32_t width, uint32_t height);
void ame_canvas_free(AmeCanvas *canvas);
int32_t ame_canvas_resize(AmeCanvas *canvas, uint32_t width, uint32_t height);
int32_t ame_canvas_clear(AmeCanvas *canvas, uint32_t color_rgba);
int32_t ame_canvas_set_rgba(AmeCanvas *canvas, uint32_t width, uint32_t height, const uint8_t *pixels, size_t byte_len);
int32_t ame_canvas_blit_rgba(AmeCanvas *canvas, int32_t dst_x, int32_t dst_y, uint32_t src_w, uint32_t src_h, const uint8_t *src_pixels, size_t src_byte_len);
int32_t ame_canvas_blit_rgba_region(AmeCanvas *canvas, uint32_t src_w, uint32_t src_h, const uint8_t *src_pixels, size_t src_byte_len, uint32_t src_x, uint32_t src_y, uint32_t region_w, uint32_t region_h, int32_t dst_x, int32_t dst_y, uint32_t dst_w, uint32_t dst_h);
int32_t ame_canvas_copy_rgba(const AmeCanvas *canvas, uint8_t *out_pixels, size_t out_byte_len);
int32_t ame_canvas_submit_commands(AmeCanvas *canvas, const AmeDrawCmd *cmds, size_t count);
const uint8_t *ame_canvas_rgba_ptr(const AmeCanvas *canvas, uint32_t *out_width, uint32_t *out_height, size_t *out_byte_len);
size_t ame_canvas_command_count(const AmeCanvas *canvas);

#ifdef __cplusplus
}
#endif

#endif
