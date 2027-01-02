const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});
    const lib_dir = b.option([]const u8, "lib-dir", "Directory containing libame_ui") orelse "../target/debug";
    const native_lib = b.path(lib_dir);
    const include_dir = b.path("../include");

    const tests = b.addTest(.{
        .root_source_file = b.path("ame_ui.zig"),
        .target = target,
        .optimize = optimize,
    });
    tests.linkLibC();
    tests.addLibraryPath(native_lib);
    tests.linkSystemLibrary("ame_ui");
    tests.addRPath(native_lib);
    const run_tests = b.addRunArtifact(tests);
    const test_step = b.step("test", "Run the Zig binding unit tests");
    test_step.dependOn(&run_tests.step);

    const smoke = b.addExecutable(.{
        .name = "ame_ui_zig_smoke",
        .root_source_file = b.path("smoke.zig"),
        .target = target,
        .optimize = optimize,
    });
    smoke.linkLibC();
    smoke.addIncludePath(include_dir);
    smoke.addLibraryPath(native_lib);
    smoke.linkSystemLibrary("ame_ui");
    smoke.addRPath(native_lib);
    b.installArtifact(smoke);

    const run_smoke = b.addRunArtifact(smoke);
    const smoke_step = b.step("smoke", "Run the Zig binding smoke test");
    smoke_step.dependOn(&run_smoke.step);
}
