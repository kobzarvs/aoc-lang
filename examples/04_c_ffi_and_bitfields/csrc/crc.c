#include "crc.h"

uint32_t crc_mix(uint32_t seed, int32_t payload) {
    uint32_t crc = seed ^ (uint32_t)payload;
    for (int i = 0; i < 32; i++) {
        if ((crc & 1u) != 0u) {
            crc = (crc >> 1) ^ 0xEDB88320u;
        } else {
            crc >>= 1;
        }
    }
    return crc;
}
