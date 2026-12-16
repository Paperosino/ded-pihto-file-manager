Keep generated properties.txt seeds in Git. For each new cc seed add
a regression_<first 12 hex digits> test to src/properties.rs with the
minimal input and the original invariant. Never edit a generated seed.
Run python3 -B scripts/check-domain.py from hics-files to replay.
