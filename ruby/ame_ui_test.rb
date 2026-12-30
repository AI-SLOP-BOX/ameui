# frozen_string_literal: true

require "minitest/autorun"
require_relative "lib/ame_ui"

class AmeUITest < Minitest::Test
  SOURCE = <<~AME
    app Counter {
      window { title: "Ruby" size: 640, 480 }
      bind count: Int = 0;
      view { Text("Count: {count}") }
    }
  AME

  def setup
    AmeUI::Native.load!(ENV.fetch("AME_UI_LIB", nil) || nil) unless AmeUI::Native.instance_variable_get(:@bound)
  end

  def test_runtime_round_trip
    runtime = AmeUI::Runtime.new(SOURCE)
    assert_equal "Counter", runtime.app_name
    assert_equal 0, runtime.get_int("count")
    runtime.set_int("count", 42)
    assert_equal 42, runtime.get_int("count")
    runtime.close
  end

  def test_canvas_round_trip
    canvas = AmeUI::Canvas.new(8, 8)
    canvas.clear(0x000000FF)
    command = AmeUI::DrawCmd.rect(1, 1, 4, 4, 0xFF0000FF)
    assert_equal 32, command.bytesize
    canvas.submit_commands(command)
    assert_equal 1, canvas.command_count
    assert_equal 8 * 8 * 4, canvas.copy_rgba.bytesize
    canvas.close
  end
end
