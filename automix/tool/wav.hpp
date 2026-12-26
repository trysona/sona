// Lecture et écriture de WAV (PCM 16/24/32 bits, flottant), pour l'outil hors ligne seulement.
#pragma once
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

struct Wav { int rate = 0, channels = 0; std::vector<float> data; int frames() const { return channels ? (int)(data.size() / channels) : 0; } };

inline bool readWav(const std::string& path, Wav& w) {
    FILE* f = std::fopen(path.c_str(), "rb"); if (!f) return false;
    std::fseek(f, 0, SEEK_END); long size = std::ftell(f); std::fseek(f, 0, SEEK_SET); std::vector<uint8_t> d(size > 0 ? size : 0); size_t got = std::fread(d.data(), 1, d.size(), f); std::fclose(f);
    if (got < 44 || std::memcmp(&d[0], "RIFF", 4) || std::memcmp(&d[8], "WAVE", 4)) return false;
    int format = 0, bits = 0; size_t p = 12;
    while (p + 8 <= d.size()) {
        uint32_t n; std::memcpy(&n, &d[p + 4], 4); const uint8_t* b = &d[p] + 8; size_t left = d.size() - p - 8;
        if (!std::memcmp(&d[p], "fmt ", 4) && left >= 16) { uint16_t v; std::memcpy(&v, b, 2); format = v; std::memcpy(&v, b + 2, 2); w.channels = v; uint32_t r; std::memcpy(&r, b + 4, 4); w.rate = r; std::memcpy(&v, b + 14, 2); bits = v; if (format == 0xFFFE && n >= 26 && left >= 26) { std::memcpy(&v, b + 24, 2); format = v; } }
        else if (!std::memcmp(&d[p], "data", 4)) {
            size_t len = n > left ? left : n, step = bits / 8; if (!step || !w.channels) return false;
            w.data.resize(len / step);
            for (size_t i = 0; i < w.data.size(); i++) {
                const uint8_t* s = b + i * step;
                if (format == 3 && bits == 32) std::memcpy(&w.data[i], s, 4);
                else if (bits == 16) { int16_t v; std::memcpy(&v, s, 2); w.data[i] = v / 32768.0f; }
                else if (bits == 24) w.data[i] = ((int32_t)((uint32_t)s[2] << 24 | (uint32_t)s[1] << 16 | (uint32_t)s[0] << 8) >> 8) / 8388608.0f;
                else if (bits == 32) { int32_t v; std::memcpy(&v, s, 4); w.data[i] = v / 2147483648.0f; }
                else return false;
            }
            return true;
        }
        p += 8 + n + (n & 1);
    }
    return false;
}

inline bool writeWav(const std::string& path, const float* x, int frames, int channels, int rate) {
    FILE* f = std::fopen(path.c_str(), "wb"); if (!f) return false;
    uint32_t bytes = (uint32_t)frames * channels * 4, riff = 36 + bytes, sixteen = 16, r = rate, bps = rate * channels * 4; uint16_t fmt = 3, ch = channels, al = channels * 4, bits = 32;
    std::fwrite("RIFF", 1, 4, f); std::fwrite(&riff, 4, 1, f); std::fwrite("WAVEfmt ", 1, 8, f); std::fwrite(&sixteen, 4, 1, f); std::fwrite(&fmt, 2, 1, f); std::fwrite(&ch, 2, 1, f); std::fwrite(&r, 4, 1, f); std::fwrite(&bps, 4, 1, f); std::fwrite(&al, 2, 1, f); std::fwrite(&bits, 2, 1, f);
    std::fwrite("data", 1, 4, f); std::fwrite(&bytes, 4, 1, f); size_t n = std::fwrite(x, 4, (size_t)frames * channels, f); std::fclose(f); return n == (size_t)frames * channels;
}
