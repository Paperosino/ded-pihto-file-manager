.PHONY: help
help:
	@echo "make test-net   Run isolated network acceptance (requires Docker)"

.PHONY: test-net
test-net:
	bash scripts/test-net.sh

.PHONY: bridge
bridge:
	mkdir -p "$${CARGO_TARGET_DIR:-target}/debug"
	$(CC) -std=c17 -Wall -Wextra -Werror -O2 native/hics-fm-fuse.c $$(pkg-config --cflags --libs fuse3) -o "$${CARGO_TARGET_DIR:-target}/debug/hics-fm-fuse"

.PHONY: mtp
mtp:
	mkdir -p "$${CARGO_TARGET_DIR:-target}/debug"
	$(CC) -std=c17 -Wall -Wextra -Werror -O2 native/hics-fm-mtp.c $$(pkg-config --cflags --libs libmtp) -o "$${CARGO_TARGET_DIR:-target}/debug/hics-fm-mtp"
