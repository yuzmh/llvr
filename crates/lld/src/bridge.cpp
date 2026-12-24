// Calls the drivers of LLD, which have no C interface.

#include <cstdlib>
#include <cstring>

#include "lld/Common/Driver.h"
#include "llvm/ADT/SmallString.h"

LLD_HAS_DRIVER(coff)
LLD_HAS_DRIVER(elf)
LLD_HAS_DRIVER(macho)
LLD_HAS_DRIVER(mingw)
LLD_HAS_DRIVER(wasm)

// Runs the driver that the first argument names. `out` receives what LLD
// prints, which the caller frees with `llvr_lld_free`, or null without memory.
// `again` tells whether LLD may be called again.
extern "C" int llvr_lld_run(const char *const *args, size_t count, char **out,
                            size_t *len, bool *again) noexcept {
  llvm::SmallString<0> text;
  llvm::raw_svector_ostream stream(text);
  const lld::DriverDef drivers[] = LLD_ALL_DRIVERS;
  lld::Result result =
      lld::lldMain(llvm::ArrayRef(args, count), stream, stream, drivers);

  *again = result.canRunAgain;
  *len = text.size();
  *out = static_cast<char *>(std::malloc(text.size() + 1));

  if (*out)
    std::memcpy(*out, text.data(), text.size());

  return result.retCode;
}

extern "C" void llvr_lld_free(char *text) noexcept { std::free(text); }
