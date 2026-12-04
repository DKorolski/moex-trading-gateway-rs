"""Pure ACL proposal generator. No Redis connection or installation command."""
import hashlib
import re

def reader_acl(dataset, password):
    if not re.fullmatch(r'[A-Za-z0-9_-]{1,64}',dataset) or len(password)<32:
        raise ValueError('dataset/password binding')
    root='finam_md_v1:'+dataset
    commands='-@all +ping +select +get +xrange +xrevrange +multi +exec'
    keys=' '.join('~'+root+':'+name for name in ('dataset','started','imoexf:sessions','imoexf:m10','imoexf:m10-frontier'))
    return 'user imoexf_reference on #'+hashlib.sha256(password.encode()).hexdigest()+' '+commands+' '+keys+'\n'
