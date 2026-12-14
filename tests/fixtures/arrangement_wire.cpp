#include <ableton/link/PeerState.hpp>
#include <cstddef>
#include <cstdint>
#include <iomanip>
#include <iostream>
#include <string>
#include <vector>

namespace al = ableton::link;
namespace discovery = ableton::discovery;
using std::chrono::microseconds;

template <typename Payload>
std::vector<std::uint8_t> bytes(const Payload& payload)
{
  std::vector<std::uint8_t> result(sizeInByteStream(payload));
  const auto end = toNetworkByteStream(payload, result.data());
  result.resize(static_cast<std::size_t>(end - result.data()));
  return result;
}

void print(const char* label, const std::vector<std::uint8_t>& data)
{
  std::cout << label << '\n';
  for (auto byte : data)
    std::cout << std::hex << std::setfill('0') << std::setw(2) << unsigned(byte);
  std::cout << '\n';
}

int main()
{
  const al::NodeId node{{8, 7, 6, 5, 4, 3, 2, 1}};
  const al::SessionId session{{1, 2, 3, 4, 5, 6, 7, 8}};
  al::PeerState peer{
    {node, session, {al::Tempo{120.}, al::Beats{1.5}, microseconds{-100}},
     {true, al::Beats{2.25}, microseconds{300}},
#ifndef LEGACY
     std::nullopt
#endif
    },
    {discovery::makeAddress("192.0.2.1"), 20809},
    discovery::UdpEndpoint{discovery::makeAddress("192.0.2.2"), 20810}};
  const auto legacy = bytes(toPayload(peer));
  print("legacy", legacy);
#ifdef LEGACY
  // Pass the modern payload as ASCII hex on stdin. The original parser must
  // skip the unknown entry without losing the endpoints that follow it.
  std::string hex;
  if (std::cin >> hex)
  {
    std::vector<std::uint8_t> modern;
    for (std::size_t i = 0; i + 1 < hex.size(); i += 2)
      modern.push_back(static_cast<std::uint8_t>(std::stoul(hex.substr(i, 2), nullptr, 16)));
    if (!(al::PeerState::fromPayload(node, modern.begin(), modern.end()) == peer))
      return 1;
    std::cout << "legacy decoder ignored artl and retained all other fields\n";
  }
#else
  peer.nodeState.arrangementTimeline =
    al::ArrangementTimeline{al::Beats{-1.25}, al::Beats{2.5}, microseconds{-42}};
  print("artl", bytes(discovery::makePayload(*peer.nodeState.arrangementTimeline)));
  print("extended", bytes(toPayload(peer)));
  if (al::PeerState::fromPayload(node, legacy.begin(), legacy.end()).arrangementTimeline())
    return 2;
#endif
}
