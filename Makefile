WASM_TARGET := wasm32-wasip2

.PHONY: help test build clean

help:
	@echo "Available targets:"
	@echo "  test   Run host-side unit tests for oakperms-core"
	@echo "  build  Build oakperms.wasm (wasm32-wasip2)"
	@echo "  clean  Clean build artifacts"

test:
	cargo test -p oakperms-core

build:
	cd crates/oakperms && cargo build --release --target $(WASM_TARGET)

clean:
	cargo clean
