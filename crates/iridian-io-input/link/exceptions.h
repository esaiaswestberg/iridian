// Link throws a std::system_error when it cannot send, such as without a network, and catches it as a
// std::runtime_error. V8 comes with its own C++ runtime, which is then used for Link as well. It does
// not know that the one is the other, because the former is in the C++ library of macOS. So nothing
// catches it, and the app ends. This has Link throw what it catches.

#pragma once

#ifdef __cplusplus

#include <stdexcept>

// Then asio, which Link uses for the network, leaves it to others to define this.
#define ASIO_NO_EXCEPTIONS 1

namespace link_asio_1_36_0 {
namespace detail {

template <typename Exception>
[[noreturn]] void throw_exception(const Exception& e)
{
  throw std::runtime_error(e.what());
}

} // namespace detail
} // namespace link_asio_1_36_0

#endif
