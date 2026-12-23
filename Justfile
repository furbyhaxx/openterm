# Validate development artifacts and backlog links.
check-artifacts:
    python3 scripts/check_artifacts.py .

# Check Hobel pin alignment.
check-pins:
    hobel check --pins-only

# Run workspace tests with strict paint-reuse check.
test:
    HOBEL_PAINT_KEEP_STRICT=1 HOBEL_ALLOW_NO_GPU=1 cargo test --workspace

# Run Hobel static performance audit.
audit:
    hobel audit --strict .

# Build Android debug APK (x86_64 for emulator).
apk-emu:
    hobel build apk --abi x86_64

# Build the Android release APKs, one for phones (arm64-v8a) and one for the emulator (x86_64).
apk-release:
    hobel build apk --abi arm64-v8a --release
    hobel build apk --abi x86_64 --release

# Preview desktop mobile shell.
run-phone:
    hobel run --mobile phone

# Preview desktop tablet shell.
run-tablet:
    hobel run --mobile tablet
