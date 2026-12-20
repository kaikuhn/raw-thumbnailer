PREFIX   ?= /usr/local
BINDIR   ?= $(PREFIX)/bin
DATADIR  ?= $(PREFIX)/share
DESTDIR  ?=

BIN := target/release/raw-thumbnailer
THUMBNAILER := target/raw-thumbnailer.thumbnailer

.PHONY: all build test bench lint install uninstall clean-cache clean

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
