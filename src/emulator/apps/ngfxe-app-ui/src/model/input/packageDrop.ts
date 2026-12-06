// SPDX-License-Identifier: MPL-2.0
// A dropped firmware package's file: the build picker's kinds, and those only a package has, which go to a build
// wherever dropped.

/** A firmware package's file by its name (the build picker's: an installer, a product file, an archive of them). */
export function isPackageFile(path: string): boolean {
  return /\.(exe|pm|zip|7z|rar)$/i.test(path);
}

/** A file only a firmware package has (an installer, a product file), which goes to a build wherever it is dropped. */
export function onlyPackageFile(path: string): boolean {
  return /\.(exe|pm)$/i.test(path);
}
