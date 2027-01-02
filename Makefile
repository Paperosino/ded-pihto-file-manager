.PHONY: help
help:
	@echo "make test-net   Run isolated network acceptance (requires Docker)"

.PHONY: test-net
test-net:
	bash scripts/test-net.sh

.PHONY: bridge
bridge:
	mkdir -p "$${CARGO_TARGET_DIR:-target}/debug"
	$(CC) -std=c17 -Wall -Wextra -Werror -O2 native/dpfm-fuse.c $$(pkg-config --cflags --libs fuse3) -o "$${CARGO_TARGET_DIR:-target}/debug/dpfm-fuse"

.PHONY: mtp
mtp:
	mkdir -p "$${CARGO_TARGET_DIR:-target}/debug"
	$(CC) -std=c17 -Wall -Wextra -Werror -O2 native/dpfm-mtp.c $$(pkg-config --cflags --libs libmtp) -o "$${CARGO_TARGET_DIR:-target}/debug/dpfm-mtp"

TEST_LEVELS := test-t0 test-t1 test-t2 test-t3 test-t4 test-t5 test-t6 test-t7 test-t8 test-t9
.PHONY: $(TEST_LEVELS)
$(TEST_LEVELS):
	python3 -B scripts/test_level.py $(patsubst test-t%,%,$@)
