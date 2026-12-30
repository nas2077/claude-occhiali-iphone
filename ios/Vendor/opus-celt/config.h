/* How io-local builds the CELT part of libopus 1.5.2: integers only, no heap, nothing optional. */
#define OPUS_BUILD 1
#define FIXED_POINT 1
#define DISABLE_FLOAT_API 1
#define VAR_ARRAYS 1
