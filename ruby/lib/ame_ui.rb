# frozen_string_literal: true

require "fiddle"
require "fiddle/import"
require "json"
require "rbconfig"

# Dependency-free Ruby binding for the AmeUI C ABI v2 (include/ame_ui.h).
# Uses Ruby stdlib `fiddle` so no native gem compilation is required.
module AmeUI
  class Error < StandardError; end

  module DrawCmd
    RECT           = 1
    ROUNDED_RECT   = 2
    LINE           = 3
    CIRCLE         = 4
    CLIP_PUSH      = 5
    CLIP_POP       = 6
    RECT_OUTLINE   = 7
    CIRCLE_OUTLINE = 8
    ROUNDED_RECT_OUTLINE = 9
    ELLIPSE              = 10
    ELLIPSE_OUTLINE      = 11
    TRIANGLE             = 12
    TRIANGLE_OUTLINE     = 13
    ARC                  = 14
    PIE                  = 15
    QUAD_BEZIER          = 16
    PIE_OUTLINE          = 17
    RING                 = 18
    RING_OUTLINE         = 19
    CAPSULE              = 20
    CAPSULE_OUTLINE      = 21
    CROSS                = 22
    DIAMOND              = 23
    DIAMOND_OUTLINE      = 24
    X_CROSS              = 25
    CHECKMARK            = 26
    HEXAGON              = 27
    HEXAGON_OUTLINE      = 28
    STAR                 = 29
    STAR_OUTLINE         = 30
    PENTAGON             = 31
    PENTAGON_OUTLINE     = 32
    OCTAGON              = 33
    OCTAGON_OUTLINE      = 34
    ARROW                = 35
    DASHED_LINE          = 36
    PARALLELOGRAM        = 37
    PARALLELOGRAM_OUTLINE = 38
    TRAPEZOID            = 39
    TRAPEZOID_OUTLINE    = 40
    DOUBLE_ARROW         = 41
    DOTTED_LINE          = 42
    CHEVRON              = 43
    RIGHT_TRIANGLE       = 44
    RIGHT_TRIANGLE_OUTLINE = 45
    CIRCLE_SEGMENT       = 46
    REGULAR_POLYGON      = 47
    REGULAR_POLYGON_OUTLINE = 48

    # Pack a 32-byte little-endian/native AmeDrawCmd struct (`uint32 kind, uint32 color_rgba, float p[6]`).
    def self.pack(kind, color_rgba, p0 = 0.0, p1 = 0.0, p2 = 0.0, p3 = 0.0, p4 = 0.0, p5 = 0.0)
      [kind, color_rgba, p0, p1, p2, p3, p4, p5].pack("LLffffff")
    end

    def self.rect(x, y, w, h, color_rgba)
      pack(RECT, color_rgba, x, y, w, h)
    end

    def self.rounded_rect(x, y, w, h, radius, color_rgba)
      pack(ROUNDED_RECT, color_rgba, x, y, w, h, radius)
    end

    def self.line(x0, y0, x1, y1, thickness, color_rgba)
      pack(LINE, color_rgba, x0, y0, x1, y1, thickness)
    end

    def self.circle(cx, cy, radius, color_rgba)
      pack(CIRCLE, color_rgba, cx, cy, radius)
    end

    def self.clip_push(x, y, w, h)
      pack(CLIP_PUSH, 0, x, y, w, h)
    end

    def self.clip_pop
      pack(CLIP_POP, 0)
    end

    def self.rect_outline(x, y, w, h, thickness, color_rgba)
      pack(RECT_OUTLINE, color_rgba, x, y, w, h, thickness)
    end

    def self.circle_outline(cx, cy, radius, thickness, color_rgba)
      pack(CIRCLE_OUTLINE, color_rgba, cx, cy, radius, thickness)
    end

    def self.rounded_rect_outline(x, y, w, h, radius, thickness, color_rgba)
      pack(ROUNDED_RECT_OUTLINE, color_rgba, x, y, w, h, radius, thickness)
    end

    def self.ellipse(cx, cy, rx, ry, color_rgba)
      pack(ELLIPSE, color_rgba, cx, cy, rx, ry)
    end

    def self.ellipse_outline(cx, cy, rx, ry, thickness, color_rgba)
      pack(ELLIPSE_OUTLINE, color_rgba, cx, cy, rx, ry, thickness)
    end

    def self.triangle(x0, y0, x1, y1, x2, y2, color_rgba)
      pack(TRIANGLE, color_rgba, x0, y0, x1, y1, x2, y2)
    end

    def self.triangle_outline(x0, y0, x1, y1, x2, y2, color_rgba)
      pack(TRIANGLE_OUTLINE, color_rgba, x0, y0, x1, y1, x2, y2)
    end

    def self.arc(cx, cy, radius, start_angle_rad, end_angle_rad, thickness, color_rgba)
      pack(ARC, color_rgba, cx, cy, radius, start_angle_rad, end_angle_rad, thickness)
    end

    def self.pie(cx, cy, radius, start_angle_rad, end_angle_rad, color_rgba)
      pack(PIE, color_rgba, cx, cy, radius, start_angle_rad, end_angle_rad)
    end

    def self.quad_bezier(x0, y0, cx, cy, x1, y1, color_rgba)
      pack(QUAD_BEZIER, color_rgba, x0, y0, cx, cy, x1, y1)
    end

    def self.pie_outline(cx, cy, radius, start_angle_rad, end_angle_rad, thickness, color_rgba)
      pack(PIE_OUTLINE, color_rgba, cx, cy, radius, start_angle_rad, end_angle_rad, thickness)
    end

    def self.ring(cx, cy, inner_radius, outer_radius, start_angle_rad, end_angle_rad, color_rgba)
      pack(RING, color_rgba, cx, cy, inner_radius, outer_radius, start_angle_rad, end_angle_rad)
    end

    def self.ring_outline(cx, cy, inner_radius, outer_radius, thickness, color_rgba)
      pack(RING_OUTLINE, color_rgba, cx, cy, inner_radius, outer_radius, thickness)
    end

    def self.capsule(x0, y0, x1, y1, radius, color_rgba)
      pack(CAPSULE, color_rgba, x0, y0, x1, y1, radius)
    end

    def self.capsule_outline(x0, y0, x1, y1, radius, thickness, color_rgba)
      pack(CAPSULE_OUTLINE, color_rgba, x0, y0, x1, y1, radius, thickness)
    end

    def self.cross(cx, cy, half_size, thickness, color_rgba)
      pack(CROSS, color_rgba, cx, cy, half_size, thickness)
    end

    def self.diamond(cx, cy, half_w, half_h, color_rgba)
      pack(DIAMOND, color_rgba, cx, cy, half_w, half_h)
    end

    def self.diamond_outline(cx, cy, half_w, half_h, thickness, color_rgba)
      pack(DIAMOND_OUTLINE, color_rgba, cx, cy, half_w, half_h, thickness)
    end

    def self.x_cross(cx, cy, half_size, thickness, color_rgba)
      pack(X_CROSS, color_rgba, cx, cy, half_size, thickness)
    end

    def self.checkmark(cx, cy, size, thickness, color_rgba)
      pack(CHECKMARK, color_rgba, cx, cy, size, thickness)
    end

    def self.hexagon(cx, cy, radius, rotation_rad, color_rgba)
      pack(HEXAGON, color_rgba, cx, cy, radius, rotation_rad)
    end

    def self.hexagon_outline(cx, cy, radius, rotation_rad, thickness, color_rgba)
      pack(HEXAGON_OUTLINE, color_rgba, cx, cy, radius, rotation_rad, thickness)
    end

    def self.star(cx, cy, outer_radius, inner_radius, rotation_rad, color_rgba)
      pack(STAR, color_rgba, cx, cy, outer_radius, inner_radius, rotation_rad)
    end

    def self.star_outline(cx, cy, outer_radius, inner_radius, rotation_rad, thickness, color_rgba)
      pack(STAR_OUTLINE, color_rgba, cx, cy, outer_radius, inner_radius, rotation_rad, thickness)
    end

    def self.pentagon(cx, cy, radius, rotation_rad, color_rgba)
      pack(PENTAGON, color_rgba, cx, cy, radius, rotation_rad)
    end

    def self.pentagon_outline(cx, cy, radius, rotation_rad, thickness, color_rgba)
      pack(PENTAGON_OUTLINE, color_rgba, cx, cy, radius, rotation_rad, thickness)
    end

    def self.octagon(cx, cy, radius, rotation_rad, color_rgba)
      pack(OCTAGON, color_rgba, cx, cy, radius, rotation_rad)
    end

    def self.octagon_outline(cx, cy, radius, rotation_rad, thickness, color_rgba)
      pack(OCTAGON_OUTLINE, color_rgba, cx, cy, radius, rotation_rad, thickness)
    end

    def self.arrow(x0, y0, x1, y1, head_size, thickness, color_rgba)
      pack(ARROW, color_rgba, x0, y0, x1, y1, head_size, thickness)
    end

    def self.dashed_line(x0, y0, x1, y1, thickness, dash_len, color_rgba)
      pack(DASHED_LINE, color_rgba, x0, y0, x1, y1, thickness, dash_len)
    end

    def self.parallelogram(x, y, w, h, skew_x, color_rgba)
      pack(PARALLELOGRAM, color_rgba, x, y, w, h, skew_x)
    end

    def self.parallelogram_outline(x, y, w, h, skew_x, thickness, color_rgba)
      pack(PARALLELOGRAM_OUTLINE, color_rgba, x, y, w, h, skew_x, thickness)
    end

    def self.trapezoid(cx, top_y, top_w, bottom_y, bottom_w, color_rgba)
      pack(TRAPEZOID, color_rgba, cx, top_y, top_w, bottom_y, bottom_w)
    end

    def self.trapezoid_outline(cx, top_y, top_w, bottom_y, bottom_w, thickness, color_rgba)
      pack(TRAPEZOID_OUTLINE, color_rgba, cx, top_y, top_w, bottom_y, bottom_w, thickness)
    end

    def self.double_arrow(x0, y0, x1, y1, head_size, thickness, color_rgba)
      pack(DOUBLE_ARROW, color_rgba, x0, y0, x1, y1, head_size, thickness)
    end

    def self.dotted_line(x0, y0, x1, y1, radius, spacing, color_rgba)
      pack(DOTTED_LINE, color_rgba, x0, y0, x1, y1, radius, spacing)
    end

    def self.chevron(cx, cy, size, angle_rad, thickness, color_rgba)
      pack(CHEVRON, color_rgba, cx, cy, size, angle_rad, thickness)
    end

    def self.right_triangle(x, y, w, h, color_rgba)
      pack(RIGHT_TRIANGLE, color_rgba, x, y, w, h)
    end

    def self.right_triangle_outline(x, y, w, h, thickness, color_rgba)
      pack(RIGHT_TRIANGLE_OUTLINE, color_rgba, x, y, w, h, thickness)
    end

    def self.circle_segment(cx, cy, radius, start_angle_rad, end_angle_rad, color_rgba)
      pack(CIRCLE_SEGMENT, color_rgba, cx, cy, radius, start_angle_rad, end_angle_rad)
    end

    def self.regular_polygon(cx, cy, radius, sides, rotation_rad, color_rgba)
      pack(REGULAR_POLYGON, color_rgba, cx, cy, radius, sides, rotation_rad)
    end

    def self.regular_polygon_outline(cx, cy, radius, sides, rotation_rad, thickness, color_rgba)
      pack(REGULAR_POLYGON_OUTLINE, color_rgba, cx, cy, radius, sides, rotation_rad, thickness)
    end
  end

  module Native
    extend Fiddle::Importer

    DEFAULT_LIB_NAMES = case RbConfig::CONFIG["host_os"]
                        when /darwin/i then ["libame_ui.dylib"]
                        when /mswin|mingw|cygwin/i then ["ame_ui.dll"]
                        else ["libame_ui.so"]
                        end.freeze

    def self.load!(path = nil)
      candidates = path ? [path] : [ENV["AME_UI_LIB"], *DEFAULT_LIB_NAMES].compact
      last_error = nil
      candidates.each do |candidate|
        begin
          dlload(candidate)
          bind_functions!
          return candidate
        rescue Fiddle::DLError => e
          last_error = e
        end
      end
      raise Error, "could not load AmeUI shared library (tried #{candidates.join(", ")}): #{last_error}"
    end

    def self.bind_functions!
      return if @bound

      extern "unsigned int ame_ui_abi_version()"
      extern "int ame_runtime_theme(void *)"
      extern "int ame_runtime_set_theme(void *, int, void **)"
      extern "void *ame_runtime_new(const char *, void **)"
      extern "void *ame_runtime_new_with_edition(const char *, unsigned int, void **)"
      extern "int ame_runtime_invoke(void *, const char *, void **)"
      extern "int ame_runtime_emit_text_change(void *, const char *, const char *, void **)"
      extern "int ame_runtime_emit_string_action(void *, const char *, const char *, void **)"
      extern "int ame_runtime_emit_checkbox_change(void *, const char *, int, void **)"
      extern "int ame_runtime_emit_number_change(void *, const char *, double, void **)"
      extern "void *ame_runtime_next_action(void *)"
      extern "void *ame_runtime_next_event_json(void *)"
      extern "void *ame_runtime_view_json(void *)"
      extern "void *ame_runtime_app_name(void *)"
      extern "int ame_runtime_get_int(void *, const char *, long long *)"
      extern "int ame_runtime_get_float(void *, const char *, double *)"
      extern "int ame_runtime_get_bool(void *, const char *, int *)"
      extern "void *ame_runtime_get_string(void *, const char *)"
      extern "int ame_runtime_set_int(void *, const char *, long long, void **)"
      extern "int ame_runtime_set_float(void *, const char *, double, void **)"
      extern "int ame_runtime_set_bool(void *, const char *, int, void **)"
      extern "int ame_runtime_set_string(void *, const char *, const char *, void **)"
      extern "int ame_runtime_set_binding_json(void *, const char *, const char *, void **)"
      extern "void *ame_runtime_window_json(void *)"
      extern "void ame_runtime_free(void *)"
      extern "void ame_string_free(void *)"

      extern "void *ame_canvas_new(unsigned int, unsigned int)"
      extern "void ame_canvas_free(void *)"
      extern "int ame_canvas_resize(void *, unsigned int, unsigned int)"
      extern "int ame_canvas_clear(void *, unsigned int)"
      extern "int ame_canvas_set_rgba(void *, unsigned int, unsigned int, const void *, size_t)"
      extern "int ame_canvas_blit_rgba(void *, int, int, unsigned int, unsigned int, const void *, size_t)"
      extern "int ame_canvas_blit_rgba_region(void *, unsigned int, unsigned int, const void *, size_t, unsigned int, unsigned int, unsigned int, unsigned int, int, int, unsigned int, unsigned int)"
      extern "int ame_canvas_copy_rgba(void *, void *, size_t)"
      extern "int ame_canvas_submit_commands(void *, const void *, size_t)"
      extern "void *ame_canvas_rgba_ptr(void *, unsigned int *, unsigned int *, size_t *)"
      extern "size_t ame_canvas_command_count(void *)"

      @bound = true
    end
  end

  def self.take_string(ptr)
    return nil if ptr.nil? || ptr.null?

    begin
      ptr.to_s.force_encoding(Encoding::UTF_8)
    ensure
      Native.ame_string_free(ptr)
    end
  end

  def self.with_error_slot
    slot = Fiddle::Pointer.malloc(Fiddle::SIZEOF_VOIDP, Fiddle::RUBY_FREE)
    slot[0, Fiddle::SIZEOF_VOIDP] = [0].pack("Q") if Fiddle::SIZEOF_VOIDP == 8
    slot[0, Fiddle::SIZEOF_VOIDP] = [0].pack("L") if Fiddle::SIZEOF_VOIDP == 4
    result = yield slot
    err_ptr = Fiddle::Pointer.new(slot[0, Fiddle::SIZEOF_VOIDP].unpack1(Fiddle::SIZEOF_VOIDP == 8 ? "Q" : "L"))
    message = AmeUI.take_string(err_ptr)
    [result, message]
  end

  class Runtime
    def initialize(source, edition: nil, lib: nil)
      Native.load!(lib) unless Native.instance_variable_get(:@bound)
      @handle, err = AmeUI.with_error_slot do |slot|
        if edition.nil?
          Native.ame_runtime_new(source.encode(Encoding::UTF_8), slot)
        else
          Native.ame_runtime_new_with_edition(source.encode(Encoding::UTF_8), edition, slot)
        end
      end
      raise Error, err || "failed to compile Ame source" if @handle.nil? || @handle.null?
    end

    def close
      return if @handle.nil? || @handle.null?

      Native.ame_runtime_free(@handle)
      @handle = nil
    end

    def app_name
      AmeUI.take_string(Native.ame_runtime_app_name(@handle))
    end

    def theme
      Native.ame_runtime_theme(@handle)
    end

    def set_theme(mode)
      ok, err = AmeUI.with_error_slot { |slot| Native.ame_runtime_set_theme(@handle, mode, slot) }
      raise Error, err || "set_theme failed" unless ok == 1
    end

    def invoke(action)
      ok, err = AmeUI.with_error_slot { |slot| Native.ame_runtime_invoke(@handle, action, slot) }
      raise Error, err || "invoke(#{action}) failed" unless ok == 1
    end

    def emit_text_change(action, value)
      ok, err = AmeUI.with_error_slot do |slot|
        Native.ame_runtime_emit_text_change(@handle, action, value.encode(Encoding::UTF_8), slot)
      end
      raise Error, err || "emit_text_change(#{action}) failed" unless ok == 1
    end

    def emit_string_action(action, value)
      ok, err = AmeUI.with_error_slot do |slot|
        Native.ame_runtime_emit_string_action(@handle, action, value.encode(Encoding::UTF_8), slot)
      end
      raise Error, err || "emit_string_action(#{action}) failed" unless ok == 1
    end

    def emit_checkbox_change(action, checked)
      ok, err = AmeUI.with_error_slot do |slot|
        Native.ame_runtime_emit_checkbox_change(@handle, action, checked ? 1 : 0, slot)
      end
      raise Error, err || "emit_checkbox_change(#{action}) failed" unless ok == 1
    end

    def emit_number_change(action, value)
      ok, err = AmeUI.with_error_slot do |slot|
        Native.ame_runtime_emit_number_change(@handle, action, value.to_f, slot)
      end
      raise Error, err || "emit_number_change(#{action}) failed" unless ok == 1
    end

    def next_action
      AmeUI.take_string(Native.ame_runtime_next_action(@handle))
    end

    def next_event
      raw = AmeUI.take_string(Native.ame_runtime_next_event_json(@handle))
      raw ? JSON.parse(raw) : nil
    end

    def view_tree
      raw = AmeUI.take_string(Native.ame_runtime_view_json(@handle))
      raw ? JSON.parse(raw) : nil
    end

    def window
      raw = AmeUI.take_string(Native.ame_runtime_window_json(@handle))
      raw ? JSON.parse(raw) : nil
    end

    def get_int(name)
      buf = "\0".b * 8
      rc = Native.ame_runtime_get_int(@handle, name, buf)
      rc == 1 ? buf.unpack1("q") : nil
    end

    def get_float(name)
      buf = "\0".b * 8
      rc = Native.ame_runtime_get_float(@handle, name, buf)
      rc == 1 ? buf.unpack1("d") : nil
    end

    def get_bool(name)
      buf = "\0".b * 4
      rc = Native.ame_runtime_get_bool(@handle, name, buf)
      rc == 1 ? buf.unpack1("l") != 0 : nil
    end

    def get_string(name)
      AmeUI.take_string(Native.ame_runtime_get_string(@handle, name))
    end

    def set_int(name, value)
      ok, err = AmeUI.with_error_slot { |slot| Native.ame_runtime_set_int(@handle, name, value, slot) }
      raise Error, err || "set_int(#{name}) failed" unless ok == 1
    end

    def set_float(name, value)
      ok, err = AmeUI.with_error_slot { |slot| Native.ame_runtime_set_float(@handle, name, value, slot) }
      raise Error, err || "set_float(#{name}) failed" unless ok == 1
    end

    def set_bool(name, value)
      ok, err = AmeUI.with_error_slot { |slot| Native.ame_runtime_set_bool(@handle, name, value ? 1 : 0, slot) }
      raise Error, err || "set_bool(#{name}) failed" unless ok == 1
    end

    def set_string(name, value)
      ok, err = AmeUI.with_error_slot { |slot| Native.ame_runtime_set_string(@handle, name, value.encode(Encoding::UTF_8), slot) }
      raise Error, err || "set_string(#{name}) failed" unless ok == 1
    end

    def set_binding(name, value)
      json = JSON.generate(value)
      ok, err = AmeUI.with_error_slot { |slot| Native.ame_runtime_set_binding_json(@handle, name, json, slot) }
      raise Error, err || "set_binding(#{name}) failed" unless ok == 1
    end
  end

  class Canvas
    attr_reader :width, :height

    def initialize(width, height, lib: nil)
      Native.load!(lib) unless Native.instance_variable_get(:@bound)
      @handle = Native.ame_canvas_new(width, height)
      raise Error, "invalid canvas dimensions #{width}x#{height}" if @handle.nil? || @handle.null?

      @width = width
      @height = height
    end

    def close
      return if @handle.nil? || @handle.null?

      Native.ame_canvas_free(@handle)
      @handle = nil
    end

    def resize(width, height)
      raise Error, "canvas resize failed" unless Native.ame_canvas_resize(@handle, width, height) == 1

      @width = width
      @height = height
    end

    def clear(color_rgba)
      raise Error, "canvas clear failed" unless Native.ame_canvas_clear(@handle, color_rgba) == 1
    end

    def submit_commands(packed_commands, count: packed_commands.bytesize / 32)
      ok = Native.ame_canvas_submit_commands(@handle, packed_commands, count)
      raise Error, "canvas submit_commands failed" unless ok == 1
    end

    def command_count
      Native.ame_canvas_command_count(@handle)
    end

    def set_rgba(width, height, bytes)
      ok = Native.ame_canvas_set_rgba(@handle, width, height, bytes, bytes.bytesize)
      raise Error, "canvas set_rgba failed" unless ok == 1

      @width = width
      @height = height
    end

    def blit_rgba(dst_x, dst_y, src_w, src_h, bytes)
      ok = Native.ame_canvas_blit_rgba(@handle, dst_x, dst_y, src_w, src_h, bytes, bytes.bytesize)
      raise Error, "canvas blit_rgba failed" unless ok == 1
    end

    def blit_rgba_region(src_w, src_h, bytes, src_x, src_y, region_w, region_h, dst_x, dst_y, dst_w, dst_h)
      ok = Native.ame_canvas_blit_rgba_region(
        @handle, src_w, src_h, bytes, bytes.bytesize,
        src_x, src_y, region_w, region_h,
        dst_x, dst_y, dst_w, dst_h
      )
      raise Error, "canvas blit_rgba_region failed" unless ok == 1
    end

    def copy_rgba
      buf = "\0".b * (@width * @height * 4)
      raise Error, "canvas copy_rgba failed" unless Native.ame_canvas_copy_rgba(@handle, buf, buf.bytesize) == 1

      buf
    end
  end
end
