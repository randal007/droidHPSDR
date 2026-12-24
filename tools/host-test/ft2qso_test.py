"""ft8qso_test.py in FT2."""
import os,sys
os.environ['MODE']='FT2'; os.execv(sys.executable,[sys.executable,os.path.join(os.path.dirname(os.path.abspath(__file__)),'ft8qso_test.py')]+sys.argv[1:])
