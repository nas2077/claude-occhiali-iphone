/* The few calls io-local makes into libopus's CELT layer: one mono 16 kHz stream of 20 ms frames,
 * as whole Opus packets (one byte that says "CELT, wideband, 20 ms, mono", then CELT's bytes).
 * The state lives in memory the caller gives; nothing here allocates. */
#include "config.h"
#include "celt.h"

#define RATE 16000
#define FRAME 320
/* An Opus packet's first byte for CELT-only, wideband, 20 ms, mono, one frame. */
#define TOC 0xB8
/* The last band of wideband sound (8 kHz) in CELT's 48 kHz layout. */
#define WIDEBAND_END 17

int io_local_celt_encoder_size(void) { return celt_encoder_get_size(1); }

int io_local_celt_encoder_rate(void *state, int bits_per_second) {
    return celt_encoder_ctl((CELTEncoder *)state, OPUS_SET_BITRATE(bits_per_second));
}

int io_local_celt_encoder_init(void *state, int bits_per_second) {
    CELTEncoder *enc = (CELTEncoder *)state;
    int err = celt_encoder_init(enc, RATE, 1, 0);
    if (err != OPUS_OK) return err;
    celt_encoder_ctl(enc, CELT_SET_SIGNALLING(0));
    celt_encoder_ctl(enc, CELT_SET_END_BAND(WIDEBAND_END));
    celt_encoder_ctl(enc, OPUS_SET_VBR(1));
    celt_encoder_ctl(enc, OPUS_SET_COMPLEXITY(0));
    celt_encoder_ctl(enc, OPUS_SET_LSB_DEPTH(16));
    return io_local_celt_encoder_rate(state, bits_per_second);
}

/* Forget what came before: the next frame is coded as the first of a stream. */
int io_local_celt_encoder_reset(void *state) {
    return celt_encoder_ctl((CELTEncoder *)state, OPUS_RESET_STATE);
}

/* One frame of 320 samples into `out`. Returns the packet's length, or a negative number. */
int io_local_celt_encode(void *state, const short *pcm, unsigned char *out, int room) {
    int len;
    if (room < 3) return OPUS_BUFFER_TOO_SMALL;
    len = celt_encode_with_ec((CELTEncoder *)state, pcm, FRAME, out + 1, room - 1, 0);
    if (len < 0) return len;
    out[0] = TOC;
    return len + 1;
}

int io_local_celt_decoder_size(void) { return celt_decoder_get_size(1); }

int io_local_celt_decoder_init(void *state) {
    CELTDecoder *dec = (CELTDecoder *)state;
    int err = celt_decoder_init(dec, RATE, 1);
    if (err != OPUS_OK) return err;
    celt_decoder_ctl(dec, CELT_SET_SIGNALLING(0));
    celt_decoder_ctl(dec, CELT_SET_END_BAND(WIDEBAND_END));
    return OPUS_OK;
}

int io_local_celt_decoder_reset(void *state) {
    return celt_decoder_ctl((CELTDecoder *)state, OPUS_RESET_STATE);
}

/* One packet into 320 samples. A packet of no bytes (`len` 0) is a frame that was lost: the
 * decoder fills it in from what came before. Returns 320, or a negative number. */
int io_local_celt_decode(void *state, const unsigned char *packet, int len, short *pcm) {
    if (len == 0) return celt_decode_with_ec((CELTDecoder *)state, 0, 0, pcm, FRAME, 0, 0);
    /* Only what the encoder above makes: CELT-only, wideband, 20 ms, mono, one frame. */
    if (len < 2 || packet[0] != TOC) return OPUS_INVALID_PACKET;
    return celt_decode_with_ec((CELTDecoder *)state, packet + 1, len - 1, pcm, FRAME, 0, 0);
}
