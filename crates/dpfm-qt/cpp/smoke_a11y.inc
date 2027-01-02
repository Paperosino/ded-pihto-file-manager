// Accessibility probe (spec 21 §3.2/§3.3/§3.6, REQ-A11Y-008/009/011/016/025/026/027/028).
//
// Two levels are checked, and both are needed: the *tree* Qt would publish over AT-SPI2
// and the *announcements* a screen reader would hear. The tree is read through
// `QAccessible::queryAccessibleInterface`, the same interface the Linux accessibility
// bridge exports, so a role or a name that a probe finds missing is missing for Orca too.
//
// Included inside `namespace hics { namespace { ... } }` in front of `SmokeProbe::check()`,
// so it may only *call* the probe. The stage machine itself is defined in
// `application.cpp` at file scope inside `namespace hics`: a member definition inside an
// anonymous namespace does not enclose `hics::SmokeProbe` and does not compile.
//
// Called from `check()` in front of the ordinary capture, once the view has published a
// row, a name and the cursor focus.

// The stage machine lives in `application.cpp`; this is only the call.
    checkAccessibility();