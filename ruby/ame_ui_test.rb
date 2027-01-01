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

  def with_stubbed_native(stubs)
    originals = {}
    stubs.each_key do |name|
      originals[name] = AmeUI::Native.method(name) if AmeUI::Native.respond_to?(name)
    end
    stubs.each { |name, impl| AmeUI::Native.define_singleton_method(name, &impl) }
    yield
  ensure
    stubs.each_key do |name|
      if originals[name]
        AmeUI::Native.define_singleton_method(name, originals[name])
      else
        AmeUI::Native.singleton_class.send(:remove_method, name)
      end
    end
  end

  def test_runtime_round_trip
    runtime = AmeUI::Runtime.new(SOURCE)
    assert_equal "Counter", runtime.app_name
    assert_equal 0, runtime.get_int("count")
    runtime.set_int("count", 42)
    assert_equal 42, runtime.get_int("count")
    runtime.close
  end

  def test_runtime_initialize_rejects_error_out_with_non_null_handle
    handle = Fiddle::Pointer.malloc(Fiddle::SIZEOF_VOIDP, Fiddle::RUBY_FREE)
    message = Fiddle::Pointer.malloc(8, Fiddle::RUBY_FREE)
    message[0, 8] = "boom\0\0\0\0"
    freed = []
    stubs = {
      ame_runtime_new: lambda do |_source, slot|
        slot[0, Fiddle::SIZEOF_VOIDP] = [message.to_i].pack("J")
        handle
      end,
      ame_runtime_free: ->(ptr) { freed << ptr.to_i },
      ame_string_free: ->(_ptr) {},
    }
    error = assert_raises(AmeUI::Error) do
      with_stubbed_native(stubs) { AmeUI::Runtime.new(SOURCE) }
    end
    assert_equal "boom", error.message
    assert_equal [handle.to_i], freed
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
