# Generate CPython reference values for the pgt numeric helpers (run inside pgt-dev:0.1).
import math, random, struct, sys
random.seed(12345)
out = open(sys.argv[1], 'w')
def hexf(x): return '%016x' % struct.unpack('<Q', struct.pack('<d', x))[0]
def esc(s): return s.encode('unicode_escape').decode('ascii').replace('\t', '\\t')
def rnd_float():
    r = random.random()
    if r < 0.3: return struct.unpack('<d', struct.pack('<Q', random.getrandbits(64)))[0]
    if r < 0.6: return random.uniform(-1e6, 1e6)
    if r < 0.8: return random.randint(-10**6, 10**6) / random.choice([1, 2, 4, 8, 10, 100, 1000, 3, 7])
    return float(random.choice(['1e16', '1e15', '9999999999999998', '1e-5', '1e-4', '0.0001', '123456789012345680', '5e-324', '0.5', '2.5', '0.125', '-0.0', '0.0', '1e22', '1e300', 'inf', '-inf', 'nan']))
def ffp(v):  # oracle port of numpy.format_float_positional (conform_reference.py)
    if math.isnan(v): return 'nan'
    if math.isinf(v): return '-inf' if v < 0 else 'inf'
    r = repr(v)
    if 'e' in r or 'E' in r:
        mant, exp = r.lower().split('e'); exp = int(exp)
        neg = mant.startswith('-'); mant = mant.lstrip('-')
        ip, _, fp = mant.partition('.'); digits = (ip + fp).lstrip('0') or '0'
        point = len(ip) + exp
        if point <= 0: s = '0.' + '0' * (-point) + digits
        elif point >= len(digits): s = digits + '0' * (point - len(digits)) + '.'
        else: s = digits[:point] + '.' + digits[point:]
        r = ('-' if neg else '') + s
    if r.endswith('.0'): r = r[:-1]
    return r
for _ in range(20000):
    x = rnd_float()
    out.write('repr\t%s\t%s\n' % (hexf(x), repr(x)))
    out.write('ffp\t%s\t%s\n' % (hexf(x), ffp(x)))
    out.write('g\t%s\t%s\n' % (hexf(x), '%g' % x))
    p = random.choice([0, 1, 2, 6, 10, 20])
    if not math.isnan(x) and abs(x) < 1e30:
        out.write('pf%d\t%s\t%s\n' % (p, hexf(x), '%.*f' % (p, x)))
alphabet = list('0123456789') * 3 + list('+-._eE ,naifINFAx\t') + ['inf', 'nan', 'NA', '1e', ' ', ' ', '\x1c']
def galaxy_guess(s):
    if '_' not in s:
        try: int(s); return 'int'
        except ValueError: pass
        try: float(s); return 'float'
        except ValueError:
            if s.strip().lower() == 'na': return 'float'
    if ',' in s: return 'list'
    return 'str' if s != '' else 'None'
for _ in range(30000):
    s = ''.join(random.choice(alphabet) for _ in range(random.randint(0, 7)))
    if '\n' in s or '\r' in s: continue
    try: iv = str(int(s))
    except ValueError: iv = 'ERR'
    try: fv = hexf(float(s))
    except ValueError: fv = 'ERR'
    out.write('int\t%s\t%s\n' % (esc(s), iv))
    out.write('float\t%s\t%s\n' % (esc(s), fv))
    out.write('guess\t%s\t%s\n' % (esc(s), galaxy_guess(s)))
# precise_xstrtod: oracle port from spec/text-tools/validation/conform_reference.py
import re
E10 = [float('1e%d' % k) for k in range(309)]
def precise_xstrtod(s):
    m = re.fullmatch(r'\s*([+-]?)(\d*)(?:\.(\d*))?(?:[eE]([+-]?\d+))?\s*', s)
    if not m or (m.group(2) == '' and (m.group(3) or '') == ''):
        raise ValueError(s)
    number = 0.0; nd = 0; exponent = 0; ndec = 0
    for ch in m.group(2):
        if nd < 17: number = number * 10.0 + (ord(ch) - 48); nd += 1
        else: exponent += 1
    for ch in (m.group(3) or ''):
        if nd >= 17: break
        number = number * 10.0 + (ord(ch) - 48); nd += 1; ndec += 1
    exponent -= ndec
    if m.group(1) == '-': number = -number
    if m.group(4): exponent += int(m.group(4))
    if exponent > 308: raise ValueError('range')
    if exponent > 0: number *= E10[exponent]
    elif exponent < -308: number = 0.0 if exponent < -616 else number / E10[-308 - exponent] / E10[308]
    elif exponent < 0: number /= E10[-exponent]
    if math.isinf(number): raise ValueError('inf')
    return number
for _ in range(40000):
    r = random.random()
    if r < 0.5:
        s = repr(rnd_float()) if random.random() < 0.5 else '%.*f' % (random.choice([6, 10, 20]), random.uniform(-1e5, 1e5))
    else:
        s = ''.join(random.choice('0123456789' * 4 + '.e+- ') for _ in range(random.randint(1, 26)))
        if random.random() < 0.3: s = s.replace('e', '') + 'e' + str(random.randint(-330, 330))
    if 'nan' in s or 'inf' in s: continue
    if re.search(r'[eE][+-]?\d{10}', s): continue  # C int overflow in the exponent (UB)
    try: v = hexf(precise_xstrtod(s))
    except (ValueError, OverflowError): v = 'ERR'
    out.write('pxs\t%s\t%s\n' % (s, v))
