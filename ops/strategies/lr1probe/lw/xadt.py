import numpy as np
RD = np.dtype([('s','<u4'),('i','<u2'),('j','u1'),('venue','u1'),('flags','u1'),('nev','u1'),('fbp','<u2'),
               ('mint','<u4'),('pool','<u4'),('user','<u4'),('payer','<u4'),('quote','<u4'),
               ('qa','<f4'),('base','<f4'),('qres','<f4'),('bres','<f4'),('ubal','<f4'),('sdp','<f4'),('fee','<u4'),('cup','<u4'),('tip','<u4')])
assert RD.itemsize == 68
FD = np.dtype([('s','<u4'),('mint','<u4'),('n','<u2'),('np','<u2'),('imin','<u2')])
