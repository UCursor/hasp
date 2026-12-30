class Hasp < Formula
  desc "Fast, offline utility suite for designers and AI workflows"
  homepage "https://github.com/UCursor/hasp"
  version "0.7.1"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/UCursor/hasp/releases/download/v#{version}/hasp-macos-arm64.tar.gz"
      sha256 "<SHA256_MACOS_ARM64>"
    end
    on_intel do
      url "https://github.com/UCursor/hasp/releases/download/v#{version}/hasp-macos-x86_64.tar.gz"
      sha256 "<SHA256_MACOS_X86_64>"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/UCursor/hasp/releases/download/v#{version}/hasp-linux-x86_64.tar.gz"
      sha256 "<SHA256_LINUX_X86_64>"
    end
    on_arm do
      url "https://github.com/UCursor/hasp/releases/download/v#{version}/hasp-linux-arm64.tar.gz"
      sha256 "<SHA256_LINUX_ARM64>"
    end
  end

  def install
    bin.install "hasp"
    doc.install "LICENSE", "THIRD_PARTY_NOTICES.md"
  end

  test do
    assert_predicate bin/"hasp", :executable?
    system bin/"hasp", "--quit"
  end
end
