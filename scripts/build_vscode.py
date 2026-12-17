"""仅用 Python 标准库构建无代码的本地 VSIX，不安装扩展。"""
import json
from pathlib import Path
from xml.sax.saxutils import escape, quoteattr
from zipfile import ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "integrations" / "vscode"


def build(output: Path) -> None:
    data = (SOURCE / "package.json").read_bytes()
    package = json.loads(data)
    if package["contributes"] != {"configurationDefaults": {"editor.accessibilitySupport": "on"}}:
        raise ValueError("只允许声明读屏优化默认值")
    if set(package) - {"name", "displayName", "description", "version", "publisher",
                       "engines", "categories", "extensionKind", "capabilities", "contributes"}:
        raise ValueError("扩展不得引入执行入口、依赖或其他行为")
    manifest = f"""<?xml version="1.0" encoding="utf-8"?>
<PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011">
  <Metadata>
    <Identity Language="zh-CN" Id={quoteattr(package['name'])} Version={quoteattr(package['version'])} Publisher={quoteattr(package['publisher'])} />
    <DisplayName>{escape(package['displayName'])}</DisplayName>
    <Description xml:space="preserve">{escape(package['description'])}</Description>
    <Properties>
      <Property Id="Microsoft.VisualStudio.Code.Engine" Value={quoteattr(package['engines']['vscode'])} />
    </Properties>
  </Metadata>
  <Installation><InstallationTarget Id="Microsoft.VisualStudio.Code" /></Installation>
  <Dependencies />
  <Assets>
    <Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true" />
    <Asset Type="Microsoft.VisualStudio.Services.Content.Details" Path="extension/README.md" Addressable="true" />
    <Asset Type="Microsoft.VisualStudio.Services.Content.License" Path="extension/LICENSE.txt" Addressable="true" />
  </Assets>
</PackageManifest>"""
    types = """<?xml version="1.0" encoding="utf-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="vsixmanifest" ContentType="text/xml" />
  <Default Extension="json" ContentType="application/json" />
  <Default Extension="md" ContentType="text/markdown" />
  <Default Extension="txt" ContentType="text/plain" />
</Types>"""
    output.parent.mkdir(parents=True, exist_ok=True)
    with ZipFile(output, "w") as archive:
        for name, content in {
            "[Content_Types].xml": types,
            "extension.vsixmanifest": manifest,
            "extension/package.json": data,
            "extension/README.md": (SOURCE / "README.md").read_bytes(),
            "extension/LICENSE.txt": (ROOT / "LICENSE").read_bytes(),
        }.items():
            archive.writestr(ZipInfo(name), content)


if __name__ == "__main__":
    target = ROOT / "target" / "glosel-selection.vsix"
    build(target)
    print(target)
