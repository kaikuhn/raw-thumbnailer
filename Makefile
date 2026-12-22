PREFIX   ?= /usr/local
BINDIR   ?= $(PREFIX)/bin
DATADIR  ?= $(PREFIX)/share
DESTDIR  ?=

BIN := target/release/raw-thumbnailer
THUMBNAILER := target/raw-thumbnailer.thumbnailer

.PHONY: all build test bench lint coverage coverage-lcov install uninstall clean-cache clean

all: build

build:
	cargo build --release

$(THUMBNAILER): data/raw-thumbnailer.thumbnailer.in
	@mkdir -p target
	sed -e 's|@BINDIR@|$(BINDIR)|g' $< > $@

test:
	cargo test

bench:
	cargo bench

lint:
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings

# Requires: cargo install cargo-llvm-cov && rustup component add llvm-tools-preview
# HTML report with uncovered lines highlighted, opened in the browser.
coverage:
	cargo llvm-cov --html --open

# lcov.info for editor integration (e.g. VS Code "Coverage Gutters").
coverage-lcov:
	cargo llvm-cov --lcov --output-path lcov.info

install: build $(THUMBNAILER)
	install -Dm755 $(BIN) $(DESTDIR)$(BINDIR)/raw-thumbnailer
	install -Dm644 $(THUMBNAILER) $(DESTDIR)$(DATADIR)/thumbnailers/raw-thumbnailer.thumbnailer

uninstall:
	rm -f $(DESTDIR)$(BINDIR)/raw-thumbnailer
	rm -f $(DESTDIR)$(DATADIR)/thumbnailers/raw-thumbnailer.thumbnailer

# Discard existing (including failed) thumbnails so Nautilus regenerates them.
clean-cache:
	rm -rf $(HOME)/.cache/thumbnails/*
	-nautilus -q

clean:
	cargo clean
