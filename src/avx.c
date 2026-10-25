#include "avx.h"
#include "hde/hde64.h"

#include <intrin.h>
#include <stdarg.h>
#include <stdlib.h>
#include <stdio.h>

#define MAX_SCAN_FILE_BYTES (512ULL * 1024ULL * 1024ULL)
#define MAX_SECTIONS 256

static void set_error(wchar_t* error, size_t error_cch, const wchar_t* fmt, ...) {
    va_list args;

    if (!error || error_cch == 0) {
        return;
    }
    va_start(args, fmt);
    _vsnwprintf_s(error, error_cch, _TRUNCATE, fmt, args);
    va_end(args);
}

RnkCpuFeatures rnk_detect_cpu(void) {
    RnkCpuFeatures features = {0};
    int regs[4] = {0};
    int max_leaf;
    unsigned __int64 xcr0 = 0;

    __cpuid(regs, 0);
    max_leaf = regs[0];
    if (max_leaf < 1) {
        return features;
    }

    __cpuid(regs, 1);
    features.sse42 = (regs[2] >> 20) & 1;
    features.osxsave = (regs[2] >> 27) & 1;
    features.avx = (regs[2] >> 28) & 1;

    if (features.osxsave) {
        xcr0 = _xgetbv(0);
    }
    features.avx_os = features.avx && (xcr0 & 0x6) == 0x6;

    if (max_leaf >= 7) {
        __cpuidex(regs, 7, 0);
        features.avx2 = features.avx_os && ((regs[1] >> 5) & 1);
        features.avx512f =
            features.avx_os && ((regs[1] >> 16) & 1) && (xcr0 & 0xE0) == 0xE0;
    }

    return features;
}

static BOOL plausible_evex(const uint8_t* p, unsigned int length) {
    if (length < 5) {
        return FALSE; /* prefix + opcode + ModR/M at minimum */
    }
    if ((p[1] & 0x0C) != 0 || (p[1] & 0x03) == 0) {
        return FALSE; /* mm must be 1..3; bits 3:2 are reserved */
    }
    if ((p[2] & 0x04) == 0) {
        return FALSE; /* EVEX P1 bit 2 is fixed to 1 */
    }
    if ((p[3] & 0x60) == 0x60) {
        return FALSE; /* L'L = 11 is reserved */
    }
    return TRUE;
}

static void count_avx(const uint8_t* code, size_t size, uint32_t rva_base, RnkAvxInfo* info) {
    size_t offset = 0;

    while (offset < size) {
        hde64s hs;
        const uint8_t* p = code + offset;
        unsigned int length = hde64_disasm(p, &hs);

        if (length == 0) {
            length = 1;
        }
        if (length > size - offset) {
            break;
        }

        if ((hs.flags & F_ERROR_LENGTH) == 0) {
            ++info->instructions;

            if ((hs.flags & F_ERROR) == 0) {
                if (p[0] == 0xC5 && length >= 2) {
                    if (p[1] & 0x04) {
                        ++info->vex256;
                    } else {
                        ++info->vex128;
                    }
                    ++info->total;
                } else if (p[0] == 0xC4 && length >= 3) {
                    if (p[2] & 0x04) {
                        ++info->vex256;
                    } else {
                        ++info->vex128;
                    }
                    ++info->total;
                } else if (p[0] == 0x62 && plausible_evex(p, length)) {
                    uint8_t p2 = p[3];
                    ++info->evex;
                    if ((p2 & 0x60) == 0x40) {
                        ++info->evex512;
                    }
                    ++info->total;
                } else if (p[0] == 0x8F && length >= 3 && (p[1] & 0x1F) >= 8) {
                    ++info->xop;
                    ++info->total;
                }
            }

            if (info->total > 0 && !info->have_first) {
                info->first_rva = rva_base + (uint32_t)offset;
                info->have_first = TRUE;
            }
        }

        offset += length;
    }
}

BOOL rnk_scan_avx_file(const wchar_t* path, RnkAvxInfo* info, wchar_t* error,
                       size_t error_cch) {
    HANDLE file;
    LARGE_INTEGER file_size;
    uint8_t* data = NULL;
    DWORD read = 0;
    DWORD code;
    const IMAGE_DOS_HEADER* dos;
    const IMAGE_NT_HEADERS64* nt;
    const IMAGE_SECTION_HEADER* sections;
    WORD section_count;
    WORD i;

    if (error && error_cch > 0) {
        error[0] = L'\0';
    }
    if (!info) {
        return FALSE;
    }
    ZeroMemory(info, sizeof(*info));

    if (!path || path[0] == L'\0') {
        set_error(error, error_cch, L"No DLL selected.");
        return FALSE;
    }

    file = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                       NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
    if (file == INVALID_HANDLE_VALUE) {
        code = GetLastError();
        set_error(error, error_cch, L"Cannot open %ls for scanning (error %lu).", path,
                  (unsigned long)code);
        return FALSE;
    }

    if (!GetFileSizeEx(file, &file_size) || file_size.QuadPart <= 0 ||
        (unsigned long long)file_size.QuadPart > MAX_SCAN_FILE_BYTES) {
        set_error(error, error_cch, L"%ls has an unsupported size for scanning.", path);
        CloseHandle(file);
        return FALSE;
    }

    data = (uint8_t*)malloc((size_t)file_size.QuadPart + 16);
    if (!data) {
        set_error(error, error_cch, L"Not enough memory to scan %ls.", path);
        CloseHandle(file);
        return FALSE;
    }
    ZeroMemory(data + file_size.QuadPart, 16);

    if (!ReadFile(file, data, (DWORD)file_size.QuadPart, &read, NULL) ||
        read != (DWORD)file_size.QuadPart) {
        code = GetLastError();
        set_error(error, error_cch, L"Reading %ls failed (error %lu).", path, (unsigned long)code);
        free(data);
        CloseHandle(file);
        return FALSE;
    }
    CloseHandle(file);

    if (read < sizeof(IMAGE_DOS_HEADER)) {
        set_error(error, error_cch, L"%ls is too small to be a PE file.", path);
        free(data);
        return FALSE;
    }

    dos = (const IMAGE_DOS_HEADER*)data;
    if (dos->e_magic != IMAGE_DOS_SIGNATURE || dos->e_lfanew <= 0 ||
        (size_t)dos->e_lfanew + sizeof(DWORD) + sizeof(IMAGE_FILE_HEADER) > read) {
        set_error(error, error_cch, L"%ls is not a valid PE file.", path);
        free(data);
        return FALSE;
    }

    nt = (const IMAGE_NT_HEADERS64*)(data + dos->e_lfanew);
    if (nt->Signature != IMAGE_NT_SIGNATURE) {
        set_error(error, error_cch, L"%ls is not a valid PE file.", path);
        free(data);
        return FALSE;
    }
    if (nt->OptionalHeader.Magic != IMAGE_NT_OPTIONAL_HDR64_MAGIC) {
        set_error(error, error_cch, L"%ls is not a 64-bit PE image.", path);
        free(data);
        return FALSE;
    }

    section_count = nt->FileHeader.NumberOfSections;
    if (section_count == 0 || section_count > MAX_SECTIONS) {
        set_error(error, error_cch, L"%ls has an invalid section count (%u).", path,
                  (unsigned)section_count);
        free(data);
        return FALSE;
    }

    sections = IMAGE_FIRST_SECTION(nt);
    if ((const uint8_t*)sections + (size_t)section_count * sizeof(IMAGE_SECTION_HEADER) >
        data + read) {
        set_error(error, error_cch, L"%ls has a truncated section table.", path);
        free(data);
        return FALSE;
    }

    for (i = 0; i < section_count; ++i) {
        const IMAGE_SECTION_HEADER* section = &sections[i];
        size_t section_size;
        const uint8_t* section_data;

        if ((section->Characteristics & IMAGE_SCN_MEM_EXECUTE) == 0 ||
            section->SizeOfRawData == 0) {
            continue;
        }
        if (section->PointerToRawData >= read) {
            continue;
        }

        section_size = section->SizeOfRawData;
        if (section_size > read - section->PointerToRawData) {
            section_size = read - section->PointerToRawData;
        }
        section_data = data + section->PointerToRawData;
        count_avx(section_data, section_size, section->VirtualAddress, info);
    }

    free(data);
    return TRUE;
}
