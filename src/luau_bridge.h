#pragma once

#include "rust/cxx.h"

struct ParseOutput;

ParseOutput parse_luau(rust::Str source);
