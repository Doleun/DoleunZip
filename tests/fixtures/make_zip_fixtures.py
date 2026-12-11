import io
import pathlib
import zipfile

here = pathlib.Path(__file__).parent


def make_cp949() -> None:
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("XXXXXXXX.txt", b"hello cp949")
    data = buffer.getvalue()
    name = "한글파일.txt".encode("cp949")
    assert len(name) == 12
    data = data.replace(b"XXXXXXXX.txt", name)
    (here / "cp949.zip").write_bytes(data)


def make_traversal() -> None:
    with zipfile.ZipFile(here / "traversal.zip", "w", zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("../evil.txt", b"should not escape")


def make_korean() -> None:
    with zipfile.ZipFile(here / "korean.zip", "w", zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("README 한국어.txt", "루트 파일".encode("utf-8"))
        archive.writestr("테스트 폴더/공백 있는 이름.txt", "공백".encode("utf-8"))
        archive.writestr("테스트 폴더/한글 파일 1.txt", "내용 1".encode("utf-8"))


make_cp949()
make_traversal()
make_korean()
print("fixtures written")
