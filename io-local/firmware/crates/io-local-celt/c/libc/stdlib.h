/* For the glasses, where there is no C library. Nothing in the build calls these three; they are
 * named in inline functions of libopus that are never used. */
#pragma once
#include <stddef.h>
void *malloc(size_t);
void *realloc(void *, size_t);
void free(void *);
#define abs(x) __builtin_abs(x)
