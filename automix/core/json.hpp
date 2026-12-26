// JSON minimal : de quoi enregistrer une analyse et un plan, et les relire.
#pragma once
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <map>
#include <string>
#include <vector>

namespace automix {

struct Json {
    enum Type { null, boolean, number, string, array, object } type = null;
    bool b = false; double n = 0; std::string s; std::vector<Json> a; std::map<std::string, Json> o;

    const Json& operator[](const char* k) const { static const Json none; auto i = o.find(k); return i == o.end() ? none : i->second; }
    double num(double d = 0) const { return type == number ? n : d; }
    bool flag(bool d = false) const { return type == boolean ? b : d; }
    std::string str(const std::string& d = "") const { return type == string ? s : d; }
    template <class T> std::vector<T> nums() const { std::vector<T> v; for (auto& x : a) v.push_back((T)x.num()); return v; }

    static bool parse(const std::string& t, Json& out) { const char* p = t.c_str(); const char* e = p + t.size(); return value(p, e, out, 0) && (skip(p, e), p == e); }

private:
    /// `strtod` dépend de la langue du téléphone (virgule décimale) : on lit nous-mêmes.
    static double number_(const char* p, const char* e, char** end) {
        const char* q = p; bool neg = q < e && *q == '-'; if (neg) q++; double v = 0; int digits = 0, exp = 0;
        while (q < e && *q >= '0' && *q <= '9') { v = v * 10 + (*q++ - '0'); digits++; }
        if (q < e && *q == '.') { q++; while (q < e && *q >= '0' && *q <= '9') { v = v * 10 + (*q++ - '0'); exp--; digits++; } }
        if (!digits) { *end = (char*)p; return 0; }
        if (q < e && (*q == 'e' || *q == 'E')) { const char* r = q + 1; bool m = r < e && *r == '-'; if (r < e && (*r == '-' || *r == '+')) r++; int x = 0; if (r < e && *r >= '0' && *r <= '9') { while (r < e && *r >= '0' && *r <= '9' && x < 400) x = x * 10 + (*r++ - '0'); exp += m ? -x : x; q = r; } }
        *end = (char*)q; return (neg ? -v : v) * std::pow(10.0, exp);
    }
    static void skip(const char*& p, const char* e) { while (p < e && (*p == ' ' || *p == '\n' || *p == '\t' || *p == '\r')) p++; }
    static bool value(const char*& p, const char* e, Json& v, int depth) {
        skip(p, e); if (p >= e || depth > 16) return false;
        if (*p == '{') {
            v.type = object; p++; skip(p, e); if (p < e && *p == '}') { p++; return true; }
            while (p < e) { Json k; skip(p, e); if (p >= e || *p != '"' || !value(p, e, k, depth + 1)) return false; skip(p, e); if (p >= e || *p++ != ':') return false; if (!value(p, e, v.o[k.s], depth + 1)) return false; skip(p, e); if (p >= e) return false; if (*p == ',') { p++; continue; } if (*p == '}') { p++; return true; } return false; }
            return false;
        }
        if (*p == '[') {
            v.type = array; p++; skip(p, e); if (p < e && *p == ']') { p++; return true; }
            while (p < e) { v.a.emplace_back(); if (!value(p, e, v.a.back(), depth + 1)) return false; skip(p, e); if (p >= e) return false; if (*p == ',') { p++; continue; } if (*p == ']') { p++; return true; } return false; }
            return false;
        }
        if (*p == '"') {
            v.type = string; p++;
            while (p < e && *p != '"') { if (*p == '\\' && p + 1 < e) { p++; if (*p == 'u') { p += p + 4 < e ? 4 : 0; v.s += '?'; } else v.s += *p == 'n' ? '\n' : *p == 't' ? '\t' : *p; p++; } else v.s += *p++; }
            if (p >= e) return false;
            p++; return true;
        }
        auto word = [&](const char* w) { size_t l = std::char_traits<char>::length(w); if ((size_t)(e - p) >= l && std::string(p, l) == w) { p += l; return true; } return false; };
        if (word("true")) { v.type = boolean; v.b = true; return true; }
        if (word("false")) { v.type = boolean; return true; }
        if (word("null")) return true;
        char* end = nullptr; v.n = number_(p, e, &end); if (end == p || !std::isfinite(v.n)) return false;
        v.type = number; p = end; return true;
    }
};

/// Écrit un objet JSON champ par champ. Les nombres n'ont jamais plus de décimales que demandé.
class JsonWriter {
public:
    JsonWriter& open(const char* k = nullptr) { key(k); out += '{'; first_ = true; return *this; }
    JsonWriter& close() { out += '}'; first_ = false; return *this; }
    JsonWriter& openArray(const char* k = nullptr) { key(k); out += '['; first_ = true; return *this; }
    JsonWriter& closeArray() { out += ']'; first_ = false; return *this; }
    JsonWriter& num(const char* k, double v, int digits = 3) { key(k); out += text(v, digits); return *this; }
    JsonWriter& flag(const char* k, bool v) { key(k); out += v ? "true" : "false"; return *this; }
    JsonWriter& str(const char* k, const std::string& v) { key(k); out += '"'; for (char c : v) { if (c == '"' || c == '\\') out += '\\'; if ((unsigned char)c >= 32) out += c; } out += '"'; return *this; }
    template <class T> JsonWriter& nums(const char* k, const std::vector<T>& v, int digits) { openArray(k); for (auto x : v) num(nullptr, x, digits); return closeArray(); }
    std::string out;
private:
    void key(const char* k) { if (!first_ && !out.empty()) out += ','; first_ = false; if (k) { out += '"'; out += k; out += "\":"; } }
    /// Indépendant de la langue du téléphone (snprintf écrirait une virgule).
    static std::string text(double v, int digits) {
        if (!std::isfinite(v)) return "0";
        double m = std::pow(10, digits); long long r = std::llround(std::fabs(v) * m), i = r / (long long)m, f = r % (long long)m;
        std::string s = (v < 0 && r) ? "-" : ""; s += std::to_string(i);
        if (f) { std::string d = std::to_string(f); d.insert(0, digits - d.size(), '0'); while (d.back() == '0') d.pop_back(); s += '.' + d; }
        return s;
    }
    bool first_ = true;
};

}  // namespace automix
