{
  lib,
  rustPlatform,
  makeWrapper,
  stdenv,
  sqlite,
  libpq,
}:
let
  so = if stdenv.hostPlatform.isDarwin then "dylib" else "so";
in
rustPlatform.buildRustPackage {
  pname = "lume";
  version = (lib.importTOML ./cli/Cargo.toml).package.version;
  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [
      ./Cargo.toml
      ./Cargo.lock
      ./browser
      ./cli
      ./client
      ./runtime
    ];
  };
  cargoLock.lockFile = ./Cargo.lock;
  cargoBuildFlags = [
    "--package=lume"
    "--package=lume-client"
  ];
  cargoTestFlags = [
    "--package=lume"
    "--package=lume-client"
    "--package=lume-runtime"
  ];
  # It reads /usr/share/zoneinfo.
  checkFlags = [ "--skip=time::tests::broken_files" ];
  nativeBuildInputs = [ makeWrapper ];

  # Programs open them when they run, and nix has no common folder for libraries.
  postPatch = ''
    substituteInPlace runtime/src/sql.rs \
      --replace-fail '[c"libsqlite3.so.0"' '[c"${lib.getLib sqlite}/lib/libsqlite3.${so}", c"libsqlite3.so.0"' \
      --replace-fail '[c"libpq.so.5"' '[c"${lib.getLib libpq}/lib/libpq.${so}", c"libpq.so.5"'
  '';

  # Programs carry it inside, so that they do not need nix where they run.
  preBuild = "unset AWS_LC_SYS_USE_SYSTEM";

  # `lume build` links with cc.
  postInstall = ''
    install -Dm644 target/*/release/liblume_client.a -t $out/lib
    wrapProgram $out/bin/lume --suffix PATH : ${lib.makeBinPath [ stdenv.cc ]}
  '';

  meta = {
    description = "Compiled language that reads like Ruby";
    homepage = "https://ceritium.github.io/lume/";
    license = lib.licenses.mit;
    mainProgram = "lume";
    platforms = [
      "aarch64-darwin"
      "aarch64-linux"
      "x86_64-linux"
    ];
  };
}
