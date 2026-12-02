"""Verify an embedded Authenticode signature and its signer on Windows."""

import ctypes
from ctypes import wintypes
import sys
from uuid import UUID


GENERIC_VERIFY_V2 = UUID("00aac56b-cd44-11d0-8cc2-00c04fc295ee")
WTD_UI_NONE = 2
WTD_CHOICE_FILE = 1
WTD_STATEACTION_VERIFY = 1
WTD_STATEACTION_CLOSE = 2
CERT_NAME_SIMPLE_DISPLAY_TYPE = 4
LOAD_LIBRARY_SEARCH_SYSTEM32 = 0x800


class WintrustFileInfo(ctypes.Structure):
    _fields_ = [
        ("cbStruct", wintypes.DWORD),
        ("pcwszFilePath", wintypes.LPCWSTR),
        ("hFile", wintypes.HANDLE),
        ("pgKnownSubject", ctypes.c_void_p),
    ]


class WintrustData(ctypes.Structure):
    _fields_ = [
        ("cbStruct", wintypes.DWORD),
        ("pPolicyCallbackData", ctypes.c_void_p),
        ("pSIPClientData", ctypes.c_void_p),
        ("dwUIChoice", wintypes.DWORD),
        ("fdwRevocationChecks", wintypes.DWORD),
        ("dwUnionChoice", wintypes.DWORD),
        ("pFile", ctypes.POINTER(WintrustFileInfo)),
        ("dwStateAction", wintypes.DWORD),
        ("hWVTStateData", wintypes.HANDLE),
        ("pwszURLReference", wintypes.LPCWSTR),
        ("dwProvFlags", wintypes.DWORD),
        ("dwUIContext", wintypes.DWORD),
        ("pSignatureSettings", ctypes.c_void_p),
    ]


class ProviderCertPrefix(ctypes.Structure):
    # Only the first two fields of the provider-owned CRYPT_PROVIDER_CERT are read.
    _fields_ = [("cbStruct", wintypes.DWORD), ("pCert", ctypes.c_void_p)]


def trusted_signer_name(path):
    if sys.platform != "win32":
        raise ValueError("Prerequisite Authenticode verification requires Windows")
    wintrust = ctypes.WinDLL("wintrust.dll", winmode=LOAD_LIBRARY_SEARCH_SYSTEM32)
    crypt32 = ctypes.WinDLL("crypt32.dll", winmode=LOAD_LIBRARY_SEARCH_SYSTEM32)

    verify = wintrust.WinVerifyTrust
    verify.argtypes = [wintypes.HWND, ctypes.c_void_p, ctypes.POINTER(WintrustData)]
    verify.restype = wintypes.LONG
    get_provider = wintrust.WTHelperProvDataFromStateData
    get_provider.argtypes = [wintypes.HANDLE]
    get_provider.restype = ctypes.c_void_p
    get_signer = wintrust.WTHelperGetProvSignerFromChain
    get_signer.argtypes = [ctypes.c_void_p, wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    get_signer.restype = ctypes.c_void_p
    get_cert = wintrust.WTHelperGetProvCertFromChain
    get_cert.argtypes = [ctypes.c_void_p, wintypes.DWORD]
    get_cert.restype = ctypes.POINTER(ProviderCertPrefix)
    get_name = crypt32.CertGetNameStringW
    get_name.argtypes = [
        ctypes.c_void_p, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p,
        wintypes.LPWSTR, wintypes.DWORD,
    ]
    get_name.restype = wintypes.DWORD

    action = ctypes.create_string_buffer(GENERIC_VERIFY_V2.bytes_le)
    info = WintrustFileInfo(cbStruct=ctypes.sizeof(WintrustFileInfo), pcwszFilePath=str(path.resolve(strict=True)))
    # Leave optional flags at their defaults so Windows applies its Authenticode policy.
    data = WintrustData(
        cbStruct=ctypes.sizeof(WintrustData),
        dwUIChoice=WTD_UI_NONE,
        dwUnionChoice=WTD_CHOICE_FILE,
        pFile=ctypes.pointer(info),
        dwStateAction=WTD_STATEACTION_VERIFY,
    )
    try:
        status = verify(None, action, ctypes.byref(data))
        if status != 0:
            raise ValueError(f"Authenticode validation failed for {path.name}: 0x{status & 0xFFFFFFFF:08X}")

        # Read the leaf signer from the verified state, never from a separate signature parse.
        provider = get_provider(data.hWVTStateData) if data.hWVTStateData else None
        signer = get_signer(provider, 0, False, 0) if provider else None
        cert = get_cert(signer, 0) if signer else None
        context = cert.contents.pCert if cert else None
        if not context:
            raise ValueError(f"Authenticode validation failed for {path.name}: signer certificate unavailable")
        chars = get_name(context, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, None, 0)
        if chars <= 1:
            raise ValueError(f"Authenticode validation failed for {path.name}: signer name unavailable")
        name = ctypes.create_unicode_buffer(chars)
        if get_name(context, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, name, chars) != chars or not name.value:
            raise ValueError(f"Authenticode validation failed for {path.name}: signer name unavailable")
        return name.value
    finally:
        data.dwStateAction = WTD_STATEACTION_CLOSE
        verify(None, action, ctypes.byref(data))


def authenticode(path, publisher):
    signer = trusted_signer_name(path)
    if signer.casefold() != publisher.casefold():
        raise ValueError(f"Unexpected prerequisite publisher for {path.name}: {signer}")
