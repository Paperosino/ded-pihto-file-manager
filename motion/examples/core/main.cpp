#include <hics/motion/spring.h>

int main() {
    using namespace hics::motion;
    using namespace std::chrono_literals;
    const auto start = Clock::now();
    Spring track(start);
    if (track.retarget(start, 1) != Step::running ||
        track.advance(start + 50ms) != Step::running)
        return 1;
    const auto sample = track.state();
    if (!(sample.value > 0 && sample.value < 1 && sample.velocity > 0))
        return 2;
    return track.advance(start + 1s) == Step::settled && track.state().value == 1 ? 0 : 3;
}
