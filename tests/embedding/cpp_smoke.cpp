#include "ame_ui.h"

#include <cassert>
#include <cmath>
#include <cstring>
#include <iostream>
#include <vector>

int main() {
    // Keep the smoke host aligned with the current C ABI declared by AmeUI.
    assert(ame_ui_abi_version() == 2);
    const char *source = R"AME(app Counter {
      window { title: "Embedded" size: 800, 600 min_size: 400, 300 }
      bind count: Int = 0;
      bind gain: Float = 1.5;
      bind status: String = "ready";
      bind done: Bool = false;
      view { VStack(spacing: 8) { Text("Count: {count}") Text("{status}") Button("Add", action: increment) } }
      action increment;
    })AME";

    char *error = nullptr;
    AmeRuntime *runtime = ame_runtime_new(source, &error);
    if (!runtime) {
        std::cerr << (error ? error : "compile failed") << '\n';
        ame_string_free(error);
        return 1;
    }

    char *name = ame_runtime_app_name(runtime);
    assert(name && std::strcmp(name, "Counter") == 0);
    ame_string_free(name);
    int64_t count = -1;
    assert(ame_runtime_get_int(runtime, "count", &count) == 1 && count == 0);
    double gain = 0.0;
    assert(ame_runtime_get_float(runtime, "gain", &gain) == 1 && std::fabs(gain - 1.5) < 1e-9);
    assert(ame_runtime_set_float(runtime, "gain", 2.25, &error) == 1 && error == nullptr);
    assert(ame_runtime_get_float(runtime, "gain", &gain) == 1 && std::fabs(gain - 2.25) < 1e-9);
    int32_t done = -1;
    assert(ame_runtime_get_bool(runtime, "done", &done) == 1 && done == 0);
    assert(ame_runtime_set_bool(runtime, "done", 1, &error) == 1 && error == nullptr);
    assert(ame_runtime_get_bool(runtime, "done", &done) == 1 && done == 1);
    char *status = ame_runtime_get_string(runtime, "status");
    assert(status && std::strcmp(status, "ready") == 0);
    ame_string_free(status);
    assert(ame_runtime_set_string(runtime, "status", "updated", &error) == 1);
    status = ame_runtime_get_string(runtime, "status");
    assert(status && std::strcmp(status, "updated") == 0);
    ame_string_free(status);
    char *window = ame_runtime_window_json(runtime);
    assert(window && std::strstr(window, "Embedded"));
    ame_string_free(window);
    assert(ame_runtime_invoke(runtime, "increment", &error) == 1);
    assert(error == nullptr);
    char *action = ame_runtime_next_action(runtime);
    assert(action && std::strcmp(action, "increment") == 0);
    ame_string_free(action);
    assert(ame_runtime_get_int(runtime, "count", &count) == 1 && count == 0);
    assert(ame_runtime_set_int(runtime, "count", 1, &error) == 1);
    assert(error == nullptr);
    assert(ame_runtime_get_int(runtime, "count", &count) == 1 && count == 1);
    char *tree = ame_runtime_view_json(runtime);
    assert(tree && std::strstr(tree, "Count: 1"));
    ame_string_free(tree);
    assert(ame_runtime_invoke(runtime, "missing", &error) == 0);
    assert(error && std::strstr(error, "unknown action"));
    ame_string_free(error);
    // The shared error slot must hold null or an Ame-owned string on the next
    // call (the next call releases the previous value); see ame_ui.h.
    error = nullptr;
    ame_runtime_free(runtime);

    const char *controls = R"AME(app Controls {
      theme dark;
      window { title: "Controls" size: 800, 600 min_size: 400, 300 }
      record Result { id: Int; label: String; }
      bind results: List<Result> = [];
      bind query: String = "";
      bind archived: Bool = false;
      action query_changed;
      action archived_changed;
      action open_result;
      view { VStack(spacing: 8) {
        TextField(query, "Search", action: query_changed)
        Checkbox("Include archived", archived, action: archived_changed)
        ForEach(results, result, key: id) {
          Button("{result.label}", action: open_result)
        }
      } }
    })AME";
    runtime = ame_runtime_new(controls, &error);
    assert(runtime && error == nullptr);
    assert(ame_runtime_theme(runtime) == 1);
    assert(ame_runtime_emit_text_change(runtime, "query_changed", "東京", &error) == 1);
    char *event = ame_runtime_next_event_json(runtime);
    assert(event && std::strstr(event, "query_changed") && std::strstr(event, "東京"));
    ame_string_free(event);
    assert(ame_runtime_emit_checkbox_change(runtime, "archived_changed", 1, &error) == 1);
    event = ame_runtime_next_event_json(runtime);
    assert(event && std::strstr(event, "archived_changed") && std::strstr(event, "true"));
    ame_string_free(event);
    assert(ame_runtime_set_string(runtime, "query", "Ame", &error) == 1);
    assert(ame_runtime_set_binding_json(runtime, "results",
        R"JSON([{"id":9,"label":"Fonts"},{"id":3,"label":"Keyboard"}])JSON", &error) == 1);
    assert(error == nullptr);
    assert(ame_runtime_set_binding_json(runtime, "results",
        R"JSON([{"id":"wrong","label":"Rejected"}])JSON", &error) == 0);
    assert(error && std::strstr(error, "List<Result>"));
    ame_string_free(error);
    error = nullptr;
    char *updated_tree = ame_runtime_view_json(runtime);
    assert(updated_tree && std::strstr(updated_tree, "Ame") && std::strstr(updated_tree, "Fonts"));
    ame_string_free(updated_tree);
    ame_runtime_free(runtime);

    // Zero-JSON binary canvas ABI smoke check.
    static_assert(sizeof(AmeDrawCmd) == 32, "AmeDrawCmd must remain 32 bytes");
    AmeCanvas *canvas = ame_canvas_new(8, 8);
    assert(canvas != nullptr);
    assert(ame_canvas_resize(canvas, 12, 12) == 1);
    assert(ame_canvas_clear(canvas, 0x000000FFu) == 1);
    const AmeDrawCmd cmds[45] = {
        {AME_DRAW_CLIP_PUSH, 0u, {0.0f, 0.0f, 12.0f, 12.0f, 0.0f, 0.0f}},
        {AME_DRAW_ROUNDED_RECT, 0x0080FFFFu, {0.0f, 0.0f, 6.0f, 6.0f, 2.0f, 0.0f}},
        {AME_DRAW_LINE, 0xFF0000FFu, {0.0f, 10.0f, 11.0f, 10.0f, 1.0f, 0.0f}},
        {AME_DRAW_RECT_OUTLINE, 0x0000FFFFu, {1.0f, 1.0f, 6.0f, 6.0f, 1.0f, 0.0f}},
        {AME_DRAW_CIRCLE_OUTLINE, 0xFFFF00FFu, {8.0f, 8.0f, 2.0f, 1.0f, 0.0f, 0.0f}},
        {AME_DRAW_ROUNDED_RECT_OUTLINE, 0xFF8800FFu, {2.0f, 2.0f, 8.0f, 8.0f, 2.0f, 1.0f}},
        {AME_DRAW_ELLIPSE, 0x00FF88FFu, {6.0f, 6.0f, 3.0f, 2.0f, 0.0f, 0.0f}},
        {AME_DRAW_ELLIPSE_OUTLINE, 0xFF00FFFFu, {6.0f, 6.0f, 4.0f, 3.0f, 1.0f, 0.0f}},
        {AME_DRAW_TRIANGLE, 0x88FF00FFu, {1.0f, 11.0f, 5.0f, 11.0f, 3.0f, 7.0f}},
        {AME_DRAW_TRIANGLE_OUTLINE, 0xFFFFFFFFu, {0.0f, 0.0f, 6.0f, 0.0f, 3.0f, 6.0f}},
        {AME_DRAW_ARC, 0x00FFFFFFu, {6.0f, 6.0f, 4.0f, 0.0f, 1.5707964f, 1.5f}},
        {AME_DRAW_PIE, 0xFF0088FFu, {3.0f, 3.0f, 4.0f, 0.0f, 1.5707964f, 0.0f}},
        {AME_DRAW_QUAD_BEZIER, 0x0088FFFFu, {0.0f, 11.0f, 6.0f, 0.0f, 11.0f, 11.0f}},
        {AME_DRAW_PIE_OUTLINE, 0xFF8800FFu, {1.5f, 1.5f, 4.0f, 0.0f, 1.5707964f, 1.0f}},
        {AME_DRAW_RING, 0x00FF88FFu, {6.0f, 6.0f, 2.0f, 4.0f, 0.0f, 6.2831855f}},
        {AME_DRAW_RING_OUTLINE, 0xFF0000FFu, {6.0f, 6.0f, 2.0f, 4.0f, 1.0f, 0.0f}},
        {AME_DRAW_CAPSULE, 0x00FF00FFu, {2.0f, 2.0f, 8.0f, 2.0f, 1.5f, 0.0f}},
        {AME_DRAW_CAPSULE_OUTLINE, 0x0000FFFFu, {2.0f, 8.0f, 8.0f, 8.0f, 1.5f, 1.0f}},
        {AME_DRAW_CROSS, 0xFFFF00FFu, {6.0f, 6.0f, 3.0f, 1.0f, 0.0f, 0.0f}},
        {AME_DRAW_DIAMOND, 0x00FFFFFFu, {6.0f, 6.0f, 3.0f, 3.0f, 0.0f, 0.0f}},
        {AME_DRAW_DIAMOND_OUTLINE, 0xFF00FFFFu, {6.0f, 6.0f, 4.0f, 4.0f, 1.0f, 0.0f}},
        {AME_DRAW_X_CROSS, 0xFF0000FFu, {6.0f, 6.0f, 3.0f, 1.0f, 0.0f, 0.0f}},
        {AME_DRAW_CHECKMARK, 0x00FF00FFu, {6.0f, 6.0f, 6.0f, 1.0f, 0.0f, 0.0f}},
        {AME_DRAW_HEXAGON, 0x0000FFFFu, {6.0f, 6.0f, 4.0f, 0.0f, 0.0f, 0.0f}},
        {AME_DRAW_HEXAGON_OUTLINE, 0xFFFF00FFu, {6.0f, 6.0f, 4.0f, 0.0f, 1.0f, 0.0f}},
        {AME_DRAW_STAR, 0x00FFFFFFu, {6.0f, 6.0f, 4.0f, 2.0f, -1.5707964f, 0.0f}},
        {AME_DRAW_STAR_OUTLINE, 0xFF00FFFFu, {6.0f, 6.0f, 4.0f, 2.0f, -1.5707964f, 1.0f}},
        {AME_DRAW_PENTAGON, 0xFF0000FFu, {6.0f, 6.0f, 4.0f, -1.5707964f, 0.0f, 0.0f}},
        {AME_DRAW_PENTAGON_OUTLINE, 0x00FF00FFu, {6.0f, 6.0f, 4.0f, -1.5707964f, 1.0f, 0.0f}},
        {AME_DRAW_OCTAGON, 0x0000FFFFu, {6.0f, 6.0f, 4.0f, 0.0f, 0.0f, 0.0f}},
        {AME_DRAW_OCTAGON_OUTLINE, 0xFFFF00FFu, {6.0f, 6.0f, 4.0f, 0.0f, 1.0f, 0.0f}},
        {AME_DRAW_ARROW, 0x00FFFFFFu, {1.0f, 6.0f, 10.0f, 6.0f, 3.0f, 1.0f}},
        {AME_DRAW_DASHED_LINE, 0xFF00FFFFu, {1.0f, 10.0f, 11.0f, 10.0f, 1.0f, 2.0f}},
        {AME_DRAW_PARALLELOGRAM, 0xFF0000FFu, {1.0f, 1.0f, 6.0f, 4.0f, 2.0f, 0.0f}},
        {AME_DRAW_PARALLELOGRAM_OUTLINE, 0x00FF00FFu, {1.0f, 1.0f, 6.0f, 4.0f, 2.0f, 1.0f}},
        {AME_DRAW_TRAPEZOID, 0x0000FFFFu, {6.0f, 2.0f, 4.0f, 8.0f, 8.0f, 0.0f}},
        {AME_DRAW_TRAPEZOID_OUTLINE, 0xFFFF00FFu, {6.0f, 2.0f, 4.0f, 8.0f, 8.0f, 1.0f}},
        {AME_DRAW_DOUBLE_ARROW, 0x00FFFFFFu, {1.0f, 6.0f, 10.0f, 6.0f, 2.5f, 1.0f}},
        {AME_DRAW_DOTTED_LINE, 0xFF00FFFFu, {1.0f, 9.0f, 10.0f, 9.0f, 1.0f, 3.0f}},
        {AME_DRAW_CHEVRON, 0xFF0000FFu, {6.0f, 6.0f, 4.0f, 0.0f, 1.0f, 0.0f}},
        {AME_DRAW_RIGHT_TRIANGLE, 0x00FF00FFu, {1.0f, 1.0f, 6.0f, 6.0f, 0.0f, 0.0f}},
        {AME_DRAW_RIGHT_TRIANGLE_OUTLINE, 0x0000FFFFu, {1.0f, 1.0f, 6.0f, 6.0f, 1.0f, 0.0f}},
        {AME_DRAW_CIRCLE_SEGMENT, 0xFFFF00FFu, {6.0f, 6.0f, 4.0f, 0.0f, 3.14159265f, 0.0f}},
        {AME_DRAW_REGULAR_POLYGON, 0x00FFFFFFu, {6.0f, 6.0f, 4.0f, 7.0f, -1.57079633f, 0.0f}},
        {AME_DRAW_REGULAR_POLYGON_OUTLINE, 0xFF00FFFFu, {6.0f, 6.0f, 4.0f, 7.0f, -1.57079633f, 1.0f}},
    };
    assert(ame_canvas_submit_commands(canvas, cmds, 45) == 1);
    assert(ame_canvas_command_count(canvas) == 45);
    uint32_t w = 0, h = 0;
    size_t byte_len = 0;
    const uint8_t *rgba = ame_canvas_rgba_ptr(canvas, &w, &h, &byte_len);
    assert(rgba && w == 12 && h == 12 && byte_len == 12 * 12 * 4);
    std::vector<uint8_t> copied(byte_len, 0);
    assert(ame_canvas_copy_rgba(canvas, copied.data(), copied.size()) == 1);
    assert(std::memcmp(copied.data(), rgba, byte_len) == 0);
    const uint8_t sprite[16] = {
        255, 0, 0, 255,   0, 255, 0, 255,
        0, 0, 255, 255,   255, 255, 255, 0,
    };
    assert(ame_canvas_blit_rgba(canvas, -1, 0, 2, 1, sprite, 8) == 1);
    assert(ame_canvas_blit_rgba_region(canvas, 2, 2, sprite, sizeof(sprite), 0, 1, 1, 1, 6, 6, 2, 2) == 1);
    rgba = ame_canvas_rgba_ptr(canvas, &w, &h, &byte_len);
    assert(rgba[0] == 0 && rgba[1] == 255 && rgba[2] == 0 && rgba[3] == 255);
    const size_t blue_idx = (7 * 12 + 7) * 4;
    assert(rgba[blue_idx] == 0 && rgba[blue_idx + 1] == 0 && rgba[blue_idx + 2] == 255 && rgba[blue_idx + 3] == 255);
    ame_canvas_free(canvas);
    return 0;
}
