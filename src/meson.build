pkgdatadir = get_option('prefix') / get_option('datadir') / meson.project_name()
extensiondir = get_option('prefix') / get_option('datadir') / meson.project_name() / 'extension'

conf = configuration_data()
conf.set_quoted('VERSION', meson.project_version())
conf.set_quoted('GETTEXT_PACKAGE', 'makethehomework')
conf.set_quoted('LOCALEDIR', get_option('prefix') / get_option('localedir'))
conf.set_quoted('PKGDATADIR', pkgdatadir)
conf.set_quoted('EXTENSIONDIR', extensiondir)

configure_file(
    input: 'config.rs.in',
    output: 'config.rs',
    configuration: conf
)

# Copy the config.rs output to the source directory.
run_command(
  'cp',
  meson.project_build_root() / 'src' / 'config.rs',
  meson.project_source_root() / 'src' / 'config.rs',
  check: true
)

cargo_bin  = find_program('cargo')

if get_option('buildtype') == 'release'
  cargo_cmd = 'set -e; env CARGO_HOME="$1" CARGO_TARGET_DIR="$2" "$3" build --manifest-path "$4" --target-dir "$2" --release; cp "$2/release/' + meson.project_name() + '" "$5"'
else
  cargo_cmd = 'set -e; env CARGO_HOME="$1" CARGO_TARGET_DIR="$2" "$3" build --manifest-path "$4" --target-dir "$2"; cp "$2/debug/' + meson.project_name() + '" "$5"'
endif

cargo_build = custom_target(
  'cargo-build',
  build_by_default: true,
  build_always_stale: true,
  output: meson.project_name(),
  console: true,
  install: true,
  install_dir: get_option('bindir'),
  command: [
    'sh', '-c', cargo_cmd,
    'sh',
    meson.project_build_root() / 'cargo-home',
    meson.project_build_root() / 'src',
    cargo_bin.full_path(),
    meson.project_source_root() / 'Cargo.toml',
    '@OUTPUT@',
  ],
)
