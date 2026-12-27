set -euo pipefail
sudo apt-get update
sudo apt-get install -y squashfs-tools
mkdir -p packages AppDir/usr/bin
curl --fail --location --retry 3 -o runtime https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
echo '2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  runtime' | sha256sum -c -
cp "$RUNNER_TEMP/desktop-binaries/shoppi" AppDir/usr/bin/
ln -s usr/bin/shoppi AppDir/AppRun
printf '[Desktop Entry]\nType=Application\nName=Shoppi\nExec=shoppi\nIcon=shoppi\nCategories=Office;\n' > AppDir/shoppi.desktop
echo '<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128"><rect width="128" height="128" rx="26" fill="#164c42"/><path d="M94 32H50a16 16 0 0 0 0 32h28a16 16 0 0 1 0 32H34" fill="none" stroke="white" stroke-width="14"/></svg>' > AppDir/shoppi.svg
ln -s shoppi.svg AppDir/.DirIcon
for version in 0.1.0 0.1.1; do
    echo "$version" > AppDir/version
    target="packages/Shoppi-$version.AppImage"
    # Build the filesystem separately. -noappend truncates an existing ELF.
    mksquashfs AppDir "$RUNNER_TEMP/$version.squashfs" -noappend -comp zstd -root-owned
    cat runtime "$RUNNER_TEMP/$version.squashfs" > "$target"
    chmod +x "$target"
    "$target" --appimage-version
done
ldd AppDir/usr/bin/shoppi
