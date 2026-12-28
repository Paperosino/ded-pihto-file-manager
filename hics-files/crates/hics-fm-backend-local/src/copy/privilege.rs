//! Decide on SUID and SGID only. Sticky belongs to the ordinary mode.
pub(crate) fn special_mode<E>(
    mode: u32,
    preserve_mode: bool,
    owner_denied: bool,
    owner_matches: impl FnOnce() -> Result<bool, E>,
) -> Result<(u32, bool), E> {
    let bits = mode & 0o6000;
    if !preserve_mode || bits == 0 {
        return Ok((0, false));
    }
    // Never transfer privileges after an ownership refusal or mismatch.
    if owner_denied || !owner_matches()? {
        return Ok((0, true));
    }
    Ok((bits, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_privileged_modes_need_an_extra_owner_probe() {
        for mode in 0..=0o7777 {
            for preserve in [false, true] {
                for denied in [false, true] {
                    for matches in [false, true] {
                        let mut called = false;
                        let result = special_mode(mode, preserve, denied, || {
                            called = true;
                            Ok::<_, ()>(matches)
                        });
                        let wanted = if preserve { mode & 0o6000 } else { 0 };
                        let kept = if denied || !matches { 0 } else { wanted };
                        assert_eq!(result, Ok((kept, kept != wanted)));
                        assert_eq!(called, wanted != 0 && !denied);
                    }
                }
            }
        }
        assert_eq!(special_mode(0o4755, true, false, || Err(5)), Err(5));
    }
}
