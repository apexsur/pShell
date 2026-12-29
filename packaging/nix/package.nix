{ lib, rustPlatform, dbus, inter, libgbm, libglvnd, noto-fonts-color-emoji, makeWrapper, quick ? false }:
rustPlatform.buildRustPackage {
	pname = "pshell";
	version = "26.12.9";
	src = lib.cleanSource ../..;
	cargoLock = {
		lockFile = ../../Cargo.lock;
		# pshell-kit and the apps come from git, at the commits Cargo.lock names.
		allowBuiltinFetchGit = true;
	};
	nativeBuildInputs = [ makeWrapper ];
	doCheck = false; # tools/dev test runs them
	# Hardly optimised, to find out whether it builds: nix flake check
	env = lib.optionalAttrs quick {
		CARGO_PROFILE_RELEASE_LTO = "false";
		CARGO_PROFILE_RELEASE_CODEGEN_UNITS = "16";
		CARGO_PROFILE_RELEASE_OPT_LEVEL = "1";
	};
	installPhase = ''
		runHook preInstall
		patchShebangs packaging
		BIN=$(find target -path '*release/pshell' -type f | head -1) PREFIX=$out SYSCONFDIR=$out/etc PAM=login packaging/install.sh
		runHook postInstall
	'';
	# It loads these two itself, when there is a graphics chip.
	postFixup = ''
		patchelf --add-rpath ${lib.makeLibraryPath [ libgbm libglvnd ]} $out/bin/pshell
		wrapProgram $out/bin/pshell --prefix PATH : ${lib.makeBinPath [ dbus ]} \
			--set-default PSHELL_FONTS ${inter}/share/fonts --set-default PSHELL_WALLPAPERS $out/share/pshell/wallpapers \
			--set-default PSHELL_EMOJI ${noto-fonts-color-emoji}/share/fonts/noto/NotoColorEmoji.ttf
		wrapProgram $out/bin/pshell-session --prefix PATH : ${lib.makeBinPath [ dbus ]}
	'';
	passthru.providedSessions = [ "pshell" ];
	meta = {
		description = "Android-style Material 3 shell for Linux phones and tablets";
		homepage = "https://github.com/apexsur/pShell";
		license = with lib.licenses; [ agpl3Plus gpl3Only asl20 cc0 mit bsd2 bsd3 zlib unicode-30 hpndSellVariant ];
		platforms = lib.platforms.linux;
		mainProgram = "pshell";
	};
}
