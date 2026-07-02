class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.37/corten"
  version "0.0.37"
  sha256 "499aa402182ef678e48b6ebc385a693df3cd9d1d91ffe24ae44972fddcd5ed0a"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.37"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "40cfded67c2f14484d7c0ec7f39f56396de172eb596dc509b88516c423cf77b1"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "a98dc9ac5b400016393f0fa87dc065c9dda315e429792177791b1fb555dc373f"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
