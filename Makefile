CARGO ?= cargo
CARGO_TARGET_DIR ?= target
PREFIX ?= /usr/local
DESTDIR ?=
export CARGO_TARGET_DIR

all: build

build:
	$(CARGO) build --release --locked

check: test

quicktest:
	$(CARGO) test --locked --test standalone

test:
	$(CARGO) test --locked

test-oracle:
	$(CARGO) test --locked --features python-oracle

install: build
	install -d "$(DESTDIR)$(PREFIX)/bin"
	install -m 755 "$(CARGO_TARGET_DIR)/release/cram" "$(DESTDIR)$(PREFIX)/bin/cram"

dist:
	$(CARGO) package --locked

clean:
	$(CARGO) clean

.PHONY: all build check quicktest test test-oracle install dist clean
