/* Opus as the glasses make it (libopus 1.5.2's CELT layer, fixed point): mono, 16 kHz, 20 ms
 * frames, each a whole Opus packet. The state lives in memory the caller gives. The same file
 * as the glasses' own `shim.c` is behind this, so both ends are one piece of code. */
#ifndef IO_LOCAL_CELT_H
#define IO_LOCAL_CELT_H

int io_local_celt_encoder_size(void);
int io_local_celt_encoder_init(void *state, int bits_per_second);
int io_local_celt_encoder_rate(void *state, int bits_per_second);
int io_local_celt_encoder_reset(void *state);
/* One frame of 320 samples into `out`. Returns the packet's length, or a negative number. */
int io_local_celt_encode(void *state, const short *pcm, unsigned char *out, int room);

int io_local_celt_decoder_size(void);
int io_local_celt_decoder_init(void *state);
int io_local_celt_decoder_reset(void *state);
/* One packet into 320 samples; a packet of no bytes is a lost frame, filled in from what came
 * before. Returns 320, or a negative number. */
int io_local_celt_decode(void *state, const unsigned char *packet, int len, short *pcm);

#endif
