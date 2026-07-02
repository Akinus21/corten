class Corten < Formula
  desc "Command-line utility"
  homepage "https://forge.akinus21.com/akinus/corten"
  url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.40/corten"
  version "0.0.40"
  sha256 "767889aa8001a404af5ce51ececdb7d3ee31c341760b907180badae67630da97"
  license "MIT"

  bottle do
    rebuild 1
    root_url "https://forge.akinus21.com/akinus/corten/releases/download/v0.0.40"
    sha256 cellar: :any_skip_relocation, x86_64_linux: "79aa6ee68c53a4a412fd3750a08c7ba4223b31e7638bb5efb463fa8ed1ee3358"
    sha256 cellar: :any_skip_relocation, arm64_linux:  "70323a38013f1330e3fc8d67c4aa3d056008f1fd78b7de3009512b359f061cd2"
  end

  def install
    bin.install "corten"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/corten --version")
  end
end
