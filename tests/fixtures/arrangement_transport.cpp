#include "src/ableton/link/tst_Controller.cpp"

namespace ableton::link
{

TEST_CASE("Mixed transport can leave stock observers disagreeing", "[rust-port-probe]")
{
  const auto arrangementPlay = StartStopState{true, Beats{2.}, microseconds{1000000}};
  const auto arrangement = ArrangementTimeline{
    Beats{2.}, Beats{2.}, arrangementPlay.timestamp};
  const auto classicStop = StartStopState{false, Beats{3.}, microseconds{1500000}};

  for (const bool classicFirst : {true, false})
  {
    CAPTURE(classicFirst);
    ObservableController observer(
      Tempo{120.}, [](std::size_t) {}, [](Tempo) {}, [](bool) {}, MockClock{});
    observer.enableStartStopSync(true);
    observer.enableArrangementSync(true);
    REQUIRE_FALSE(observer.clientState().startStopState.isPlaying);
    const auto session = observer.sessionId();
    if (classicFirst)
    {
      observer.handleStartStopStateFromSession(session, classicStop, std::nullopt);
    }
    observer.handleStartStopStateFromSession(session, arrangementPlay, arrangement);
    for (int repeat = 0; repeat < 3; ++repeat)
    {
      observer.handleStartStopStateFromSession(session, classicStop, std::nullopt);
      observer.handleStartStopStateFromSession(session, arrangementPlay, arrangement);
    }
    CHECK(observer.sessionState().startStopState == classicStop);
    REQUIRE(observer.sessionState().arrangementTimeline);
    CHECK(observer.clientState().startStopState.isPlaying == !classicFirst);
  }
}

TEST_CASE("Retimestamping arrangement alone can shift the local beat anchor", "[rust-port-probe]")
{
  const auto session = Timeline{Tempo{120.}, Beats{0.}, microseconds{0}};
  const auto client = Timeline{Tempo{120.}, Beats{0.}, microseconds{0}};
  const auto original = ArrangementTimeline{Beats{2.}, Beats{2.}, microseconds{1000000}};
  auto newerTimestamp = original;
  newerTimestamp.timestamp += microseconds{500000};

  const auto origin = [&](ArrangementTimeline arrangement, GhostXForm transform) {
    return detail::mapArrangementTimelineFromSessionToClient(
      arrangement, session, client, transform).beatOrigin;
  };
  const auto idealClock = GhostXForm{1., microseconds{0}};
  const auto driftingClock = GhostXForm{1.001, microseconds{0}};
  CHECK(origin(original, idealClock) == origin(newerTimestamp, idealClock));
  CHECK(!(origin(original, driftingClock) == origin(newerTimestamp, driftingClock)));
}

} // namespace ableton::link
