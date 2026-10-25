#include "../src/inject.h"

#include <stdio.h>
#include <stdlib.h>
#include <wchar.h>

int wmain(int argc, wchar_t** argv) {
    RnkInjectInfo info;
    wchar_t error[4096];
    unsigned long pid;

    if (argc != 3) {
        fwprintf(stderr, L"usage: %ls <pid> <dll>\n", argv[0]);
        return 2;
    }

    pid = wcstoul(argv[1], NULL, 10);
    if (rnk_inject_dll((DWORD)pid, argv[2], &info, error, ARRAYSIZE(error))) {
        wprintf(L"OK: %ls\n", error);
        if (info.packaged) {
            wprintf(L"package: %ls\n", info.package_family);
        }
        if (info.acl_granted) {
            wprintf(L"ACL: granted ALL APPLICATION PACKAGES\n");
        } else if (info.acl_already_present) {
            wprintf(L"ACL: already present\n");
        }
        return 0;
    }
    fwprintf(stderr, L"FAIL: %ls\n", error);
    if (info.remote_error != 0) {
        fwprintf(stderr, L"remote error: %lu\n", (unsigned long)info.remote_error);
    }
    if (info.acl_error != 0) {
        fwprintf(stderr, L"ACL error: %lu\n", (unsigned long)info.acl_error);
    }
    return 1;
}
