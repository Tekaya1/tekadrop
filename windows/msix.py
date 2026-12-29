#!/usr/bin/env python3
"""Packs TekaDrop for the Microsoft Store, on any system and without the
Windows SDK. The Store signs the package, so it is not signed here, and
Windows does not install it directly.

    windows/msix.py tekadrop.exe WebView2Loader.dll out.msix \\
        --name 12345Tekaya.TekaDrop --publisher CN=XXXXXXXX-... --display Tekaya

The three values are in Partner Center, the app, "Product identity". The Store
refuses a package in which one letter of them is different.
"""
import argparse
import base64
import hashlib
import json
import re
import subprocess
import tempfile
import zipfile
from pathlib import Path
from xml.sax.saxutils import quoteattr, escape

ROOT = Path(__file__).resolve().parent.parent
BLOCK = 64 * 1024
MANIFEST = """<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
  xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
  xmlns:uap10="http://schemas.microsoft.com/appx/manifest/uap/windows10/10"
  xmlns:desktop="http://schemas.microsoft.com/appx/manifest/desktop/windows10"
  xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
  IgnorableNamespaces="uap uap10 desktop rescap">
  <Identity Name={name} Publisher={publisher} Version="{version}.0" ProcessorArchitecture="x64" />
  <Properties>
    <DisplayName>TekaDrop</DisplayName>
    <PublisherDisplayName>{display}</PublisherDisplayName>
    <Logo>Assets\\StoreLogo.png</Logo>
  </Properties>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0" MaxVersionTested="10.0.26100.0" />
  </Dependencies>
  <Resources>
    <Resource Language="en-us" />
    <Resource Language="fr-fr" />
  </Resources>
  <Applications>
    <Application Id="TekaDrop" Executable="tekadrop.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="TekaDrop" Description="Move files, text and notes between your own devices" BackgroundColor="transparent" Square150x150Logo="Assets\\Square150x150Logo.png" Square44x44Logo="Assets\\Square44x44Logo.png" />
      <Extensions>
        <desktop:Extension Category="windows.startupTask" Executable="tekadrop.exe" EntryPoint="Windows.FullTrustApplication" uap10:Parameters="--hidden">
          <desktop:StartupTask TaskId="TekaDropStart" Enabled="false" DisplayName="TekaDrop" />
        </desktop:Extension>
      </Extensions>
    </Application>
  </Applications>
  <Capabilities>
    <Capability Name="internetClientServer" />
    <Capability Name="privateNetworkClientServer" />
    <rescap:Capability Name="runFullTrust" />
  </Capabilities>
</Package>
"""
TYPES = """<?xml version="1.0" encoding="utf-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="exe" ContentType="application/x-msdownload"/><Default Extension="dll" ContentType="application/x-msdownload"/><Default Extension="png" ContentType="image/png"/><Default Extension="xml" ContentType="application/vnd.ms-appx.manifest+xml"/><Override PartName="/AppxBlockMap.xml" ContentType="application/vnd.ms-appx.blockmap+xml"/></Types>"""


def picture(size: int) -> bytes:
    with tempfile.NamedTemporaryFile(suffix=".png") as out:
        subprocess.run(["rsvg-convert", "-w", str(size), "-h", str(size), ROOT / "src-tauri/icons/icon.svg", "-o", out.name], check=True)
        return Path(out.name).read_bytes()


def main() -> None:
    args = argparse.ArgumentParser()
    for name in ("exe", "loader", "out", "--name", "--publisher", "--display"):
        args.add_argument(name, **({"required": True} if name.startswith("-") else {"type": Path}))
    a = args.parse_args()
    if not re.fullmatch(r"[A-Za-z0-9.-]{3,50}", a.name) or not a.publisher.startswith("CN="):
        args.error("copy the values exactly from Partner Center")
    version = json.loads((ROOT / "package.json").read_text())["version"]
    files = {
        "tekadrop.exe": a.exe.read_bytes(),
        "WebView2Loader.dll": a.loader.read_bytes(),
        "Assets/StoreLogo.png": picture(50),
        "Assets/Square44x44Logo.png": picture(44),
        "Assets/Square150x150Logo.png": picture(150),
        "AppxManifest.xml": MANIFEST.format(
            name=quoteattr(a.name), publisher=quoteattr(a.publisher), version=version, display=escape(a.display)).encode(),
    }
    # Stored, not compressed: each block is then its plain hash.
    blocks = ['<?xml version="1.0" encoding="UTF-8" standalone="no"?>\n<BlockMap xmlns="http://schemas.microsoft.com/appx/2010/blockmap" HashMethod="http://www.w3.org/2001/04/xmlenc#sha256">']
    for name, data in files.items():
        hashes = "".join(
            f'<Block Hash="{base64.b64encode(hashlib.sha256(data[i:i + BLOCK]).digest()).decode()}"/>' for i in range(0, len(data), BLOCK))
        windows_name = name.replace("/", "\\")
        blocks.append(f'<File Name="{windows_name}" Size="{len(data)}" LfhSize="{30 + len(name)}">{hashes}</File>')
    blocks.append("</BlockMap>")
    files["AppxBlockMap.xml"] = "".join(blocks).encode()
    files["[Content_Types].xml"] = TYPES.encode()
    with zipfile.ZipFile(a.out, "w", zipfile.ZIP_STORED) as package:
        for name, data in files.items():
            package.writestr(zipfile.ZipInfo(name), data)
    print(f"{a.out}: {a.name} {version}.0")


main()
