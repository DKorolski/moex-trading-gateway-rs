"""Portable metadata-only edge cases; real Linux cap0 is checked separately."""
import os,tempfile,unittest
from pathlib import Path
from unittest.mock import patch
import resource_observer as observer

class AofPermissions(unittest.TestCase):
    def test_permission_error_is_unknown_not_zero(self):
        with tempfile.TemporaryDirectory() as d,patch.object(observer.os,'scandir',side_effect=PermissionError):
            self.assertEqual(observer.aof_size(Path(d)),(None,False))
    def test_empty_readable_directory_is_proven_zero(self):
        with tempfile.TemporaryDirectory() as d:self.assertEqual(observer.aof_size(Path(d)),(0,True))
    def test_missing_directory_is_unknown(self):
        with tempfile.TemporaryDirectory() as d:self.assertEqual(observer.aof_size(Path(d)/'missing'),(None,False))
    def test_real_nested_sizes_no_file_contents(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);(root/'aof').mkdir();(root/'aof'/'part').write_bytes(b'12345678901234567')
            self.assertEqual(observer.aof_size(root),(17,True))
    def test_symlink_or_partial_scan_never_claims_complete(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);(root/'part').write_bytes(b'123');(root/'link').symlink_to(root/'part')
            self.assertEqual(observer.aof_size(root),(None,False));(root/'link').unlink()
            self.assertEqual(observer.aof_size(root,limit=0),(None,False))

if __name__=='__main__':unittest.main()
