#ifndef AOC_EXAMPLE_CRC_H
#define AOC_EXAMPLE_CRC_H

#include <stdint.h>

/* Детерминированный 32-битный шаг контрольной суммы (полином CRC-32 IEEE). */
uint32_t crc_mix(uint32_t seed, int32_t payload);

#endif
